//! POSIX patterns as GNU grep and sed read them, for Rust's regex engine; those with back references and Perl's for one
//! that tries every way.
use crate::tables::{self, T};
use crate::util::*;
use memchr::{memchr, memrchr};
use regex_automata::{Anchored, Input, MatchKind, hybrid, meta, util::captures::Captures, util::syntax};
use std::fmt::Write;

#[path = "perl.rs"]
mod perl;

#[derive(Clone, Copy, Default)]
pub struct Opts {
    pub extended: bool,
    pub icase: bool,
    pub utf8: bool,
    /// sed's rules: `\n` and the like mean the characters, and what grep only warns of is an error.
    pub sed: bool,
    /// `sed --posix`: without GNU's own operators.
    pub posix: bool,
    /// That, or POSIXLY_CORRECT: a backslash in `[...]` is one.
    pub strict: bool,
    /// The text is many lines, and a match lies in one of them (grep).
    pub lines: bool,
    /// `^` and `$` are the ends of every line in the text, not just of all of it.
    pub multi: bool,
}

/// One pattern in the form for plain ASCII text (`ascii`) and in the one for any text (`wide`).
struct Both {
    ascii: String,
    wide: String,
}

impl Both {
    fn add(&mut self, s: &str) {
        self.ascii.push_str(s);
        self.wide.push_str(s);
    }
    fn len(&self) -> (usize, usize) {
        (self.ascii.len(), self.wide.len())
    }
    fn wrap(&mut self, at: (usize, usize)) {
        self.ascii.insert_str(at.0, "(?:");
        self.wide.insert_str(at.1, "(?:");
        self.add(")");
    }
}

#[derive(Default)]
struct Seen {
    /// The ASCII form isn't right for any text.
    differs: bool,
    /// The first match found may be shorter than the longest one, which POSIX wants.
    order: bool,
    /// More than plain characters.
    special: bool,
    /// Back references.
    back: bool,
    groups: usize,
    /// Groups that are closed already.
    closed: Vec<usize>,
    warnings: Vec<String>,
}

/// A byte that isn't part of a character stands for itself.
const RAW: u32 = 0x10ff00;

fn raw(c: char) -> Option<u8> {
    (c as u32 >= RAW).then(|| (c as u32 - RAW) as u8)
}

fn chars(b: &[u8], utf8: bool) -> Vec<char> {
    let (mut v, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let n = if b[i] < 0x80 || !utf8 { 1 } else { char_len(b, i) };
        if b[i] < 0x80 { v.push(b[i] as char) } else if n == 1 { v.push(char::from_u32(RAW + b[i] as u32).unwrap()) } else { v.extend(std::str::from_utf8(&b[i..i + n]).unwrap().chars()) }
        i += n;
    }
    v
}

fn class(name: &str) -> Option<(T, &'static str)> {
    Some(match name {
        "alpha" => (tables::ALPHA, "a-zA-Z"),
        "digit" => (&[(48, 57)], "0-9"),
        "alnum" => (tables::ALNUM, "a-zA-Z0-9"),
        "upper" => (tables::UPPER, "A-Z"),
        "lower" => (tables::LOWER, "a-z"),
        "punct" => (tables::PUNCT, "!-/:-@\\[-`{-~"),
        "space" => (tables::SPACE, r"\t\x0b\x0c\r "),
        "blank" => (tables::BLANK, r"\t "),
        "graph" => (tables::GRAPH, "!-~"),
        "print" => (tables::PRINT, " -~"),
        "cntrl" => (tables::CNTRL, r"\x00-\x09\x0b-\x1f\x7f"),
        "xdigit" => (&[(48, 57), (65, 70), (97, 102)], "0-9a-fA-F"),
        _ => return None,
    })
}

fn ranges(s: &mut String, t: T) {
    for (a, b) in t {
        let _ = write!(s, r"\x{{{a:x}}}-\x{{{b:x}}}");
    }
}

fn literal(p: &mut Both, c: char, o: &Opts, seen: &mut Seen) {
    if let Some(b) = raw(c) {
        let _ = write!(p.ascii, r"\x{b:02x}");
        let _ = write!(p.wide, r"(?-u:\x{b:02x})");
    } else if c.is_ascii() {
        if c.is_ascii_alphanumeric() || c == '_' || c == ' ' { p.ascii.push(c); p.wide.push(c) } else { p.add(&format!(r"\x{:02x}", c as u32)) }
        // K and s have relatives outside ASCII.
        if o.icase && matches!(c, 'k' | 'K' | 's' | 'S') { seen.differs = true }
    } else {
        p.ascii.push_str("(?:");
        for b in c.encode_utf8(&mut [0; 4]).bytes() { let _ = write!(p.ascii, r"\x{b:02x}"); }
        p.ascii.push(')');
        let _ = write!(p.wide, r"\x{{{:x}}}", c as u32);
        if o.icase { seen.differs = true }
    }
}

const BRACKET: &str = "Unmatched [, [^, [:, [., or [=";

/// `\t`, `\x41` and so on in sed: the character and how many were read behind the backslash.
fn sed_escape(s: &[char]) -> Result<Option<(char, usize)>, String> {
    match s {
        ['c', '\\', '\\', ..] => Ok(Some(('\x1c', 3))),
        ['c', '\\', _, ..] => Err("recursive escaping after \\c not allowed".into()),
        s => Ok(sed_code(s)),
    }
}

fn sed_code(s: &[char]) -> Option<(char, usize)> {
    let code = |from: usize, most: usize, radix: u32| {
        let n = s[from.min(s.len())..].iter().take(most).take_while(|c| c.is_digit(radix)).count();
        if n == 0 { return None }
        let v = s[from..from + n].iter().fold(0, |v, c| v * radix + c.to_digit(radix).unwrap()) as u8;
        Some((if v < 0x80 { v as char } else { char::from_u32(RAW + v as u32).unwrap() }, from + n))
    };
    match s.first()? {
        'a' => Some(('\x07', 1)), 'f' => Some(('\x0c', 1)), 'n' => Some(('\n', 1)), 'r' => Some(('\r', 1)), 't' => Some(('\t', 1)), 'v' => Some(('\x0b', 1)),
        'c' => s.get(1).filter(|c| c.is_ascii()).map(|c| (((c.to_ascii_uppercase() as u8) ^ 0x40) as char, 2)),
        'd' => code(1, 3, 10), 'o' => code(1, 3, 8), 'x' => code(1, 2, 16),
        _ => None,
    }
}

/// `[...]` from just behind the opening bracket.
fn bracket(s: &[char], i: &mut usize, p: &mut Both, o: &Opts, seen: &mut Seen) -> Result<(), String> {
    let begin = *i;
    // For sed a missing end comes before everything else that may be wrong.
    bracket_at(s, i, p, o, seen).map_err(|e| if o.sed && !closes(s, begin) { BRACKET.into() } else { e })
}

/// Whether what starts behind a `[` has its `]`.
fn closes(s: &[char], begin: usize) -> bool {
    let mut i = begin + (s.get(begin) == Some(&'^')) as usize;
    let first = i;
    while let Some(c) = s.get(i) {
        if *c == ']' && i > first { return true }
        i += 1;
        if *c == '[' && let Some(k @ ('.' | '=' | ':')) = s.get(i) {
            match (i + 1..s.len()).find(|&e| s[e] == *k && s.get(e + 1) == Some(&']')) { Some(e) => i = e + 2, None => return false }
        }
    }
    false
}

fn bracket_at(s: &[char], i: &mut usize, p: &mut Both, o: &Opts, seen: &mut Seen) -> Result<(), String> {
    let not = s.get(*i) == Some(&'^');
    if not { *i += 1 }
    let (mut a, mut w, mut first) = (String::new(), String::new(), true);
    let begin = *i;
    let mut classes = 0;
    // One end of a range: a character, `[.x.]` or `[=x=]`.
    let one = |i: &mut usize| -> Result<char, String> {
        let c = *s.get(*i).ok_or(BRACKET)?;
        *i += 1;
        if c == '[' && let Some(k @ ('.' | '=')) = s.get(*i) {
            let end = (*i + 1..s.len()).find(|&e| s[e] == *k && s.get(e + 1) == Some(&']')).ok_or(BRACKET)?;
            let inner = &s[*i + 1..end];
            *i = end + 2;
            return if inner.len() == 1 { Ok(inner[0]) } else { Err("Invalid collation character".into()) };
        }
        if c == '\\' && o.sed && !o.strict && let Some((c, n)) = sed_escape(&s[*i..])? { *i += n; return Ok(c) }
        Ok(c)
    };
    loop {
        if *s.get(*i).ok_or(BRACKET)? == ']' && !first { *i += 1; break }
        first = false;
        if s[*i] == '[' && s.get(*i + 1) == Some(&':') {
            let end = (*i + 2..s.len()).find(|&k| s[k] == ':' && s.get(k + 1) == Some(&']')).ok_or(BRACKET)?;
            let name: String = s[*i + 2..end].iter().collect();
            // Without regard to case, GNU takes these two for any letter.
            let (t, ascii) = class(if o.icase && matches!(name.as_str(), "upper" | "lower") { "alpha" } else { &name }).ok_or("Invalid character class name")?;
            a.push_str(ascii);
            if o.utf8 { ranges(&mut w, t) }
            if !o.lines && matches!(name.as_str(), "space" | "cntrl") { a.push_str(r"\n"); w.push_str(r"\n") }
            if !matches!(name.as_str(), "digit" | "xdigit") { seen.differs = true }
            *i = end + 2;
            classes += 1;
            continue;
        }
        let c = one(i)?;
        if s.get(*i) == Some(&'-') && s.get(*i + 1).is_some_and(|n| *n != ']') {
            *i += 1;
            if s[*i] == '[' && s.get(*i + 1) == Some(&':') { return Err("Invalid range end".into()) }
            let to = one(i)?;
            classes += 1;
            let value = |c: char| raw(c).map_or(c as u32, |b| b as u32);
            let (from, to) = (value(c), value(to));
            if from > to { return Err("Invalid range end".into()) }
            // A newline in between never counts where the text is lines.
            for (x, y) in if o.lines && from <= 10 && to >= 10 { vec![(from, 9), (11, to)] } else { vec![(from, to)] } {
                if x > y { continue }
                let most = if o.utf8 { 0x7f } else { 0xff };
                if x <= most { let _ = write!(a, r"\x{:02x}-\x{:02x}", x, y.min(most)); }
                let _ = write!(w, r"\x{{{x:x}}}-\x{{{y:x}}}");
            }
            if o.icase || to > 0x7f { seen.differs = true }
            continue;
        }
        if let Some(b) = raw(c) {
            let _ = write!(a, r"\x{b:02x}");
        } else if c.is_ascii() {
            let r = format!(r"\x{:02x}", c as u32);
            a.push_str(&r);
            w.push_str(&r);
            if o.icase && matches!(c, 'k' | 'K' | 's' | 'S') { seen.differs = true }
        } else {
            // Such a character can't be in plain ASCII text.
            let _ = write!(w, r"\x{{{:x}}}", c as u32);
            seen.differs = true;
        }
    }
    let inner = &s[begin..*i - 1];
    if classes == 0 && inner.len() > 2 && inner[0] == ':' && inner[inner.len() - 1] == ':' && inner.iter().any(|c| *c != ':') {
        return Err(CLASS.into());
    }
    if not {
        seen.differs = true;
        let nl = if o.lines || o.multi { r"\n" } else { "" };
        if a.is_empty() && nl.is_empty() { p.ascii.push_str(r"[\x00-\xff]") } else { p.ascii.push_str(&format!("[^{nl}{a}]")) }
        if w.is_empty() && nl.is_empty() { p.wide.push_str(r"[\x{0}-\x{10ffff}]") } else { p.wide.push_str(&format!("[^{nl}{w}]")) }
    } else {
        if a.is_empty() { p.ascii.push_str(r"[^\x00-\xff]") } else { p.ascii.push_str(&format!("[{a}]")) }
        if w.is_empty() { p.wide.push_str(r"[^\x{0}-\x{10ffff}]") } else { p.wide.push_str(&format!("[{w}]")) }
    }
    Ok(())
}

/// Whether this goes on with `n,m}` where n is the larger one.
fn backwards(s: &[char]) -> bool {
    let Some(end) = s.iter().position(|c| *c == '}') else { return false };
    let t: String = s[..end].iter().collect();
    let number = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| t.parse::<u32>().ok()).flatten();
    t.split_once(',').is_some_and(|(a, b)| matches!((number(a), number(b)), (Some(a), Some(b)) if a > b))
}

/// `{n,m}` from just behind the brace: the text for Rust. None if it isn't one and `lenient`, else that is an error.
fn interval(s: &[char], i: &mut usize, extended: bool, lenient: bool) -> Result<Option<String>, String> {
    let mut k = *i;
    // Goes up to the next comma or the end: the number, whether it is one, and what is there.
    let mut num = || {
        let (mut n, mut good) = (None, true);
        loop {
            let pair = s.get(k) == Some(&'\\') && k + 1 < s.len();
            k += pair as usize;
            let Some(c) = s.get(k).copied() else { return (n, false, None) };
            k += 1;
            if c == '}' && pair != extended { return (n, good, Some('}')) }
            if c == ',' { return (n, good, Some(',')) }
            match c.to_digit(10) { Some(d) if !pair => n = Some((n.unwrap_or(0) * 10 + d).min(100_000)), _ => good = false }
        }
    };
    const CONTENT: &str = "Invalid content of \\{\\}";
    let wrong = |at: Option<char>| if lenient { Ok(None) } else { Err(if at.is_none() { "Unmatched \\{" } else { CONTENT }.to_string()) };
    let (a, mut good, mut at) = num();
    let comma = at == Some(',');
    // Even grep doesn't take these two as they are.
    if good && a.is_none() && at == Some('}') { return Err(CONTENT.into()) }
    let mut b = a;
    if good && comma { (b, good, at) = num() }
    if good && comma && at == Some(',') { return Err(CONTENT.into()) }
    if !good || at != Some('}') { return wrong(at) }
    if a.is_none() && b.is_none() { *i = k; return Ok(Some("*".into())) }
    let low = a.unwrap_or(0);
    if b.is_some_and(|b| low > b) { return Err(CONTENT.into()) }
    if low.max(b.unwrap_or(0)) > 32767 { return Err("Regular expression too big".into()) }
    *i = k;
    Ok(Some(if !comma { format!("{{{low}}}") } else { b.map_or(format!("{{{low},}}"), |b| format!("{{{low},{b}}}")) }))
}

fn translate(s: &[char], o: &Opts, p: &mut Both, seen: &mut Seen) -> Result<(), String> {
    let mut i = 0;
    /// The last thing that can be repeated: where it starts, and whether it is repeated already or a group.
    struct Atom { at: (usize, usize), repeated: bool, group: bool }
    let mut atom: Option<Atom> = None;
    let mut open: Vec<((usize, usize), usize)> = Vec::new();
    // At the start of the pattern, a group or an alternative.
    let mut fresh = true;
    // The same, also behind `^` and the like; and whether an operator without anything to repeat came right before.
    let (mut start_of, mut skipped) = (true, false);
    // A back reference can't mean a group of another alternative: the groups closed before this one, and in the others.
    let mut frames: Vec<(Vec<usize>, Vec<usize>)> = vec![(seen.closed.clone(), Vec::new())];
    // Where the anchor right before is.
    let mut anchor: Option<(usize, usize)> = None;
    let base = seen.groups;
    let boundary = |c| if matches!(c, 'w' | 'W') { ("alnum", "_") } else { ("space", if o.lines { "" } else { r"\n" }) };
    while i < s.len() {
        let c = s[i];
        i += 1;
        let escaped = c == '\\';
        let c = if escaped { let c = *s.get(i).ok_or("Trailing backslash")?; i += 1; c } else { c };
        // Both kinds write the same operators, with the backslash the other way round.
        let op = matches!(c, '(' | ')' | '{' | '|' | '+' | '?') && escaped != o.extended && !(o.posix && escaped && matches!(c, '|' | '+' | '?'));
        let here = p.len();
        let was_fresh = std::mem::replace(&mut fresh, false);
        let was_skipped = std::mem::replace(&mut skipped, false);
        let was_anchor = anchor.take();
        let new = Some(Atom { at: here, repeated: false, group: false });
        if op && c == '(' {
            seen.groups += 1;
            open.push((here, seen.groups));
            frames.push((seen.closed.clone(), Vec::new()));
            p.add("(");
            atom = None;
            fresh = true;
            start_of = true;
            continue;
        }
        // An ordinary character for grep -E if nothing is open, and behind an operator that has nothing to repeat.
        if op && c == ')' && !(o.extended && (!o.sed || o.strict) && (open.is_empty() || was_skipped)) {
            let (at, n) = open.pop().ok_or("Unmatched ) or \\)")?;
            seen.closed.extend(frames.pop().unwrap().1);
            seen.closed.push(n);
            start_of = false;
            p.add(")");
            atom = Some(Atom { at, repeated: false, group: true });
            continue;
        }
        if op && c == '|' {
            seen.order = true;
            p.add("|");
            atom = None;
            fresh = true;
            start_of = true;
            let (before, others) = frames.last_mut().unwrap();
            others.append(&mut seen.closed);
            seen.closed = before.clone();
            continue;
        }
        if (op && matches!(c, '+' | '?' | '{')) || (!escaped && c == '*') {
            let start = i;
            // With nothing in front, grep takes `{}` as it is.
            let empty = c == '{' && !o.sed && s.get(i) == Some(&'}');
            let Some(a) = &atom else {
                // Of `{3,1}` with nothing in front, grep -E looks for `3,1}`.
                if c == '{' && o.extended && !o.sed && backwards(&s[i..]) { start_of = false; continue }
                // grep takes an interval for an anchor, too; not so the other operators.
                if let Some(at) = was_anchor && c == '{' && !o.sed && !empty && (o.extended || !start_of) && let Some(q) = interval(s, &mut i, o.extended, o.extended)? {
                    if start_of { seen.warnings.push("{...} at start of expression".into()) }
                    start_of = false;
                    p.wrap(at);
                    p.add(&q);
                    continue;
                }
                i = start;
                // Nothing to repeat.
                if !o.extended {
                    if c == '{' && o.sed { return Err("Invalid preceding regular expression".into()) }
                    literal(p, c, o, seen);
                    atom = new;
                    start_of = false;
                    continue;
                }
                if o.sed { return Err("Invalid preceding regular expression".into()) }
                if empty || (c == '{' && interval(s, &mut i, true, true)?.is_none()) {
                    i = start;
                    literal(p, c, o, seen);
                    atom = new;
                    start_of = false;
                    continue;
                }
                if start_of { seen.warnings.push(format!("{} at start of expression", if c == '{' { "{...}".to_string() } else { c.to_string() })) }
                skipped = c != '{';
                fresh = was_fresh;
                continue;
            };
            let q = if c != '{' { c.to_string() } else {
                match interval(s, &mut i, o.extended, o.extended && !o.sed)? {
                    Some(q) => q,
                    // Not an interval, so grep -E takes it as it is.
                    None => { i = start; literal(p, c, o, seen); atom = new; continue }
                }
            };
            if a.repeated && o.sed && !o.extended && matches!(c, '*' | '{') { return Err("Invalid preceding regular expression".into()) }
            if a.group || a.repeated { seen.order = true }
            if a.repeated { p.wrap(a.at) }
            p.add(&q);
            atom = Some(Atom { at: a.at, repeated: true, group: a.group });
            continue;
        }
        let gnu = escaped && !o.posix;
        if !(!escaped && matches!(c, '^' | '$')) && !(gnu && matches!(c, 'b' | 'B' | '<' | '>' | '`' | '\'')) { start_of = false }
        if !escaped && c == '^' && (o.extended || was_fresh) {
            p.add("^");
            atom = None;
            anchor = Some(here);
            fresh = !o.extended;
        } else if !escaped && c == '$' && (o.extended || i == s.len() || (s[i] == '\\' && matches!(s.get(i + 1), Some(')' | '|')))) {
            p.add("$");
            atom = None;
            anchor = Some(here);
        } else if !escaped && c == '[' {
            bracket(s, &mut i, p, o, seen)?;
            atom = new;
        } else if !escaped && c == '.' {
            if o.lines || o.multi { p.add(r"[^\n]") } else { p.ascii.push_str(r"[\x00-\xff]"); p.wide.push_str(r"[\x{0}-\x{10ffff}]") }
            seen.differs = true;
            atom = new;
        } else if gnu && matches!(c, 'w' | 'W' | 's' | 'S') {
            let not = c.is_ascii_uppercase();
            let (name, more) = boundary(c.to_ascii_lowercase());
            let (t, a) = class(name).unwrap();
            let mut w = String::new();
            ranges(&mut w, t);
            let start = if !not { "[" } else if o.lines { r"[^\n" } else { "[^" };
            p.ascii.push_str(&format!("{start}{a}{more}]"));
            p.wide.push_str(&format!("{start}{w}{more}]"));
            seen.differs = true;
            atom = new;
        } else if gnu && matches!(c, 'b' | 'B' | '<' | '>') {
            p.add(match c { 'b' => r"\b", 'B' => r"\B", '<' => r"\b{start}", _ => r"\b{end}" });
            seen.differs = true;
            atom = None;
            anchor = Some(here);
        } else if gnu && matches!(c, '`' | '\'') {
            p.add(match (c, o.lines) { ('`', false) => r"\A", (_, false) => r"\z", ('`', _) => "^", _ => "$" });
            atom = None;
        } else if escaped && c.is_ascii_digit() && c != '0' {
            let n = c as usize - '0' as usize;
            if !seen.closed.contains(&(base + n)) { return Err("Invalid back reference".into()) }
            p.add(&format!("(?:\\{})", base + n));
            seen.back = true;
            atom = new;
        } else {
            let c = if escaped && o.sed && let Some((c, n)) = sed_escape(&s[i - 1..])? { i += n - 1; c } else { c };
            literal(p, c, o, seen);
            atom = new;
        }
    }
    if open.is_empty() { Ok(()) } else { Err("Unmatched ( or \\(".into()) }
}

/// Puts in the brace that `\x{10ffNN` still needs.
fn close_raw(t: &str) -> String {
    let mut parts = t.split(r"(?:\x{10ff");
    let mut s = parts.next().unwrap().to_string();
    for p in parts { s.push_str(r"(?:\x{10ff"); s.push_str(&p[..2]); s.push('}'); s.push_str(&p[2..]) }
    s
}

type Longest = (hybrid::dfa::DFA, hybrid::dfa::Cache);

pub struct Re {
    kind: Kind,
    pub groups: usize,
    /// Just characters: neither lines nor zero bytes matter.
    pub plain: bool,
    /// sed: whether its groups were compared with what a replacement wants.
    pub counted: bool,
    lines: bool,
    /// What grep says about a pattern.
    pub warnings: Vec<String>,
    /// What the last search found in its text (see Memo).
    memo: Memo,
}

/// `Back` goes line by line; its number is added to bytes that aren't text to make them characters.
/// The fast engine beside it finds the lines that come into question at all.
#[derive(Clone)]
enum Kind { Fast(Box<Fast>), Back(Vec<fancy_regex::Regex>, u32, Option<Box<Fast>>) }

struct Fast {
    ascii: meta::Regex,
    /// For text that isn't plain ASCII; built when there is some.
    wide: Option<Wide>,
    longest: Option<Longest>,
    text: String,
    icase: bool,
    multi: bool,
    non_ascii_at: usize,
    caps: [Option<(meta::Regex, Captures)>; 2],
}

struct Wide {
    text: String,
    longest: bool,
    built: Option<(meta::Regex, Option<Longest>)>,
}

pub const CLASS: &str = "character class syntax is [[:space:]], not [:space:]";
const BIG: &str = "Regular expression too big";

fn syntax(unicode: bool, icase: bool, multi: bool) -> syntax::Config {
    syntax::Config::new().unicode(unicode).utf8(false).multi_line(multi).case_insensitive(icase).nest_limit(12_000)
}

fn build(p: &str, unicode: bool, icase: bool, multi: bool) -> Result<meta::Regex, String> {
    meta::Regex::builder().configure(meta::Config::new().utf8_empty(false).nfa_size_limit(Some(200 << 20))).syntax(syntax(unicode, icase, multi)).build(p).map_err(|_| BIG.into())
}

fn build_longest(p: &str, unicode: bool, icase: bool, multi: bool) -> Option<Longest> {
    let dfa = hybrid::dfa::DFA::builder()
        .configure(hybrid::dfa::DFA::config().match_kind(MatchKind::All).unicode_word_boundary(true).skip_cache_capacity_check(true))
        .thompson(regex_automata::nfa::thompson::Config::new().utf8(false))
        .syntax(syntax(unicode, icase, multi)).build(p).ok()?;
    let cache = dfa.create_cache();
    Some((dfa, cache))
}

impl Clone for Re {
    /// For another thread; the engines keep their working memory per copy.
    fn clone(&self) -> Re {
        Re { kind: self.kind.clone(), groups: self.groups, plain: self.plain, counted: self.counted, lines: self.lines, warnings: Vec::new(), memo: Memo::default() }
    }
}

impl Clone for Fast {
    fn clone(&self) -> Fast {
        Fast {
            ascii: self.ascii.clone(),
            wide: self.wide.as_ref().map(|w| Wide { text: w.text.clone(), longest: w.longest, built: None }),
            longest: self.longest.as_ref().map(|(d, _)| (d.clone(), d.create_cache())),
            text: self.text.clone(), icase: self.icase, multi: self.multi, non_ascii_at: 0, caps: [None, None],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Whole { No, Word, Line }

impl Re {
    /// `spans`: it matters where exactly a match ends, not just which lines have one.
    pub fn new(patterns: &[&[u8]], fixed: bool, whole: Whole, spans: bool, o: Opts) -> Result<Re, String> {
        let (mut p, mut seen) = (Both { ascii: String::new(), wide: String::new() }, Seen::default());
        let (mut parts, mut wrong) = (Vec::new(), Vec::new());
        for (i, pat) in patterns.iter().enumerate() {
            if i > 0 { p.add("|"); seen.order = true; seen.special = true }
            let from = (p.len(), seen.groups);
            let text = chars(pat, o.utf8);
            let special = seen.special;
            if fixed { for c in text { literal(&mut p, c, &o, &mut seen) } } else { if let Err(e) = translate(&text, &o, &mut p, &mut seen) { wrong.push(if e == BRACKET && !wrong.is_empty() { "Invalid regular expression".into() } else { e }) } seen.special = special || text.iter().any(|c| !(c.is_alphanumeric() || " _-:/,;=<>\"'#%&@!~`".contains(*c))) }
            parts.push(from);
        }
        // Every one with a mistake is named.
        if !wrong.is_empty() { return Err(wrong.join(&format!("\n{}: ", String::from_utf8_lossy(crate::util::prog())))) }
        if patterns.is_empty() { p.add(r"[^\x00-\xff]"); seen.differs = false; seen.special = true }
        if seen.back {
            // One by one, or the numbers of the groups would be others.
            let (mut list, mut hint) = (Vec::new(), None);
            for (i, ((_, at), before)) in parts.iter().enumerate() {
                let end = parts.get(i + 1).map_or(p.wide.len(), |n| n.0.1 - 1);
                let mut text = p.wide[*at..end.max(*at)].to_string();
                for n in 1..=9 { text = text.replace(&format!("(?:\\{})", before + n), &format!("(?:\\{n})")) }
                // Bytes that aren't text have characters of their own there.
                let text = text.replace(r"(?-u:\x", r"(?:\x{10ff");
                let text = close_raw(&text).replace(r"\b{start}", r"(?<!\w)(?=\w)").replace(r"\b{end}", r"(?<=\w)(?!\w)");
                if parts.len() == 1 && !text.contains(r"\x{10ff") { hint = perl::hint(&text, &o) }
                list.push(Self::back(&match whole { Whole::Word => format!(r"(?<!\w)(?:{text})(?!\w)"), Whole::Line => format!("^(?:{text})$"), Whole::No => text }, &o)?);
            }
            return Ok(Re { kind: Kind::Back(list, RAW, hint), groups: seen.groups, plain: false, counted: false, lines: o.lines, warnings: seen.warnings, memo: Memo::default() });
        }
        if whole != Whole::No {
            seen.differs |= whole == Whole::Word;
            seen.special = true;
            p.wrap((0, 0));
            let (a, z) = if whole == Whole::Word { (r"\b{start-half}", r"\b{end-half}") } else { ("^", "$") };
            p.ascii.insert_str(0, a);
            p.wide.insert_str(0, a);
            p.add(z);
        }
        let longest = spans && seen.order;
        let two = o.utf8 && seen.differs;
        let multi = o.lines || o.multi;
        Ok(Re {
            counted: false,
            kind: Kind::Fast(Box::new(Fast {
                ascii: build(&p.ascii, false, o.icase, multi)?,
                longest: if longest { build_longest(&p.ascii, false, o.icase, multi) } else { None },
                wide: two.then_some(Wide { text: p.wide, longest, built: None }),
                text: p.ascii, icase: o.icase, multi, non_ascii_at: 0, caps: [None, None],
            })),
            groups: seen.groups,
            plain: !seen.special && !two,
            lines: o.lines,
            warnings: seen.warnings,
            memo: Memo::default(),
        })
    }

    fn back(p: &str, o: &Opts) -> Result<fancy_regex::Regex, String> {
        let flags = [if o.icase { "i" } else { "" }, if o.lines || o.multi { "m" } else { "" }].concat();
        fancy_regex::RegexBuilder::new(&if flags.is_empty() { p.to_string() } else { format!("(?{flags}){p}") }).backtrack_limit(50_000_000).build().map_err(|e| e.to_string())
    }

    /// Has to be called when the text is another one than at the last search.
    pub fn new_text(&mut self) {
        self.memo = Memo::default();
        if let Kind::Fast(f) | Kind::Back(_, _, Some(f)) = &mut self.kind { f.non_ascii_at = 0 }
    }

    /// The next match in `b[at..stop]`; with `lines`, `at` is a line's start or behind the last match in the same line.
    #[inline]
    pub fn find(&mut self, b: &[u8], at: usize, stop: usize) -> Option<(usize, usize)> {
        // Every text is searched from its start first. Another one can lie in the same place, as long as the last (sed's line).
        if at == 0 { self.memo = Memo::default() }
        let lines = self.lines;
        match &mut self.kind {
            Kind::Fast(f) => f.find(b, at, stop, lines, &mut self.memo),
            Kind::Back(v, raw, hint) => {
                let memo = &mut self.memo;
                let mut at = at;
                loop {
                    // (In the middle of a line what's before counts, too, so there it can't help.)
                    if let Some(h) = hint && (at == 0 || lines && b[at - 1] == b'\n') {
                        let (first, _) = h.find(b, at, stop, lines, memo)?;
                        if lines && let Some(i) = memrchr(b'\n', &b[at..first]) { at += i + 1; if at >= stop { return None } }
                    }
                    let start = if lines { memo.prep(b, at); memo.start } else { 0 };
                    let end = if lines { memo.next_nl(b, at).min(stop) } else { stop };
                    if let Some(s) = back_find(v, *raw, &b[start..end], at - start) { return s[0].map(|(a, z)| (start + a, start + z)) }
                    if end >= stop || end + 1 >= stop { return None }
                    at = end + 1;
                }
            }
        }
    }

    /// The groups of the match `m` that `find` gave for this text; the first one is the match itself.
    pub fn captures(&mut self, line: &[u8], m: (usize, usize), spans: &mut Vec<Option<(usize, usize)>>) {
        spans.clear();
        match &mut self.kind {
            Kind::Back(v, raw, _) => if let Some(s) = back_find(v, *raw, line, m.0) { spans.extend(s) },
            Kind::Fast(f) => f.captures(line, m, spans),
        }
        if spans.is_empty() { spans.push(Some(m)) }
    }
}

/// The first match of any of these, the longest one if they start at the same place.
fn back_find(v: &[fancy_regex::Regex], raw: u32, b: &[u8], at: usize) -> Option<Vec<Option<(usize, usize)>>> {
    // Text that isn't valid gets a character of its own for every wrong byte; then places have to be counted back.
    let (text, places);
    let (t, at2): (&str, usize) = match std::str::from_utf8(b) {
        Ok(t) if utf8_locale() || b.is_ascii() => { places = None; (t, at) }
        _ => {
            let (mut s, mut to) = (String::new(), Vec::new());
            let mut i = 0;
            let mut start = 0;
            while i < b.len() {
                if i >= at && start == 0 && at > 0 { start = s.len() }
                let n = char_len(b, i);
                let from = s.len();
                if n > 1 { s.push_str(std::str::from_utf8(&b[i..i + n]).unwrap()) } else if b[i] < 0x80 { s.push(b[i] as char) } else { s.push(char::from_u32(raw + b[i] as u32).unwrap()) }
                to.resize(s.len(), i);
                to[from] = i;
                i += n;
            }
            if at >= b.len() { start = s.len() }
            to.push(b.len());
            text = s;
            places = Some(to);
            (&text, start)
        }
    };
    let back = |p: usize| places.as_ref().map_or(p, |to| to[p]);
    let mut best: Option<Vec<Option<(usize, usize)>>> = None;
    for re in v {
        let c = match re.captures_from_pos(t, at2) { Ok(Some(c)) => c, Ok(None) => continue, Err(_) => { warn("exceeded PCRE's backtracking limit"); continue } };
        let s: Vec<_> = (0..c.len()).map(|i| c.get(i).map(|m| (back(m.start()), back(m.end())))).collect();
        let better = best.as_ref().is_none_or(|o| { let (o, n) = (o[0].unwrap(), s[0].unwrap()); n.0 < o.0 || (n.0 == o.0 && n.1 > o.1) });
        if better { best = Some(s) }
    }
    best
}

/// What the last search found in its text, so that the next one doesn't scan the text from its start again. Before, a long
/// line with many matches (grep -o, -w, sed s///g) cost the whole line, up to the match, for every match.
#[derive(Clone, Copy)]
pub struct Memo {
    key: (usize, usize),
    /// Bytes before `at` are looked at: the line of `at` starts at `start`; `plain`: it is ASCII up to `at`.
    at: usize, start: usize, plain: bool,
    /// The next newline at or after `nl_from` is at `nl`, so it is the next one for any `at` in between.
    nl_from: usize, nl: usize,
    /// Bytes before `odd_at` are looked at: the line of `odd_at` starts at `odd_start`.
    odd_at: usize, odd_start: usize,
    /// Whether the whole text is ASCII, once asked.
    all_ascii: Option<bool>,
}

impl Default for Memo {
    fn default() -> Memo { Memo::fresh((0, 0)) }
}

impl Memo {
    fn fresh(key: (usize, usize)) -> Memo {
        Memo { key, at: 0, start: 0, plain: true, nl_from: 1, nl: 0, odd_at: 0, odd_start: 0, all_ascii: None }
    }
    /// Makes `at` the position the text is searched from. Starts over for another text, or one that goes back.
    fn prep(&mut self, b: &[u8], at: usize) {
        let key = (b.as_ptr() as usize, b.len());
        if self.key != key || at < self.at { *self = Memo::fresh(key) }
        let seg = &b[self.at..at];
        match memrchr(b'\n', seg) {
            Some(i) => { self.start = self.at + i + 1; self.plain = b[self.start..at].is_ascii() }
            None => if self.plain { self.plain = seg.is_ascii() },
        }
        self.at = at;
    }
    fn all_ascii(&mut self, b: &[u8]) -> bool { *self.all_ascii.get_or_insert_with(|| b.is_ascii()) }
    fn next_nl(&mut self, b: &[u8], at: usize) -> usize {
        if !(self.nl_from <= at && at <= self.nl) {
            self.nl_from = at;
            self.nl = memchr(b'\n', &b[at..]).map_or(b.len(), |i| at + i);
        }
        self.nl
    }
    /// Where the line that `odd` is in starts (0 if it's the first). Called with `odd` going up.
    fn line_of(&mut self, b: &[u8], odd: usize) -> usize {
        if odd < self.odd_at { self.odd_at = 0; self.odd_start = 0 }
        if let Some(i) = memrchr(b'\n', &b[self.odd_at..odd]) { self.odd_start = self.odd_at + i + 1 }
        self.odd_at = odd;
        self.odd_start
    }
}

impl Fast {
    fn end(longest: &mut Option<Longest>, b: &[u8], start: usize, end: usize, stop: usize) -> usize {
        let Some((dfa, cache)) = longest else { return end };
        dfa.try_search_fwd(cache, &Input::new(b).range(start..stop).anchored(Anchored::Yes)).ok().flatten().map_or(end, |m| m.offset())
    }

    fn wide(&mut self) -> &mut (meta::Regex, Option<Longest>) {
        let (icase, multi) = (self.icase, self.multi);
        let w = self.wide.as_mut().unwrap();
        w.built.get_or_insert_with(|| {
            let longest = if w.longest { build_longest(&w.text, true, icase, multi) } else { None };
            (build(&w.text, true, icase, multi).unwrap_or_else(|e| die(2, e)), longest)
        })
    }

    #[inline]
    fn find(&mut self, b: &[u8], at: usize, stop: usize, lines: bool, memo: &mut Memo) -> Option<(usize, usize)> {
        let plain_engine = self.wide.is_none() || { memo.prep(b, at); !lines && memo.all_ascii(b) };
        if plain_engine {
            let m = self.ascii.search(&Input::new(b).range(at..stop))?;
            return Some((m.start(), Self::end(&mut self.longest, b, m.start(), m.end(), stop)));
        }
        if !lines {
            let (engine, longest) = self.wide();
            let m = engine.search(&Input::new(b).range(at..stop))?;
            return Some((m.start(), Self::end(longest, b, m.start(), m.end(), stop)));
        }
        let mut at = at;
        loop {
            // Up to the line with the next character outside ASCII the simple form is right.
            memo.prep(b, at);
            if self.non_ascii_at <= at { self.non_ascii_at = non_ascii(b, at).unwrap_or(b.len()) }
            let odd = self.non_ascii_at.min(stop);
            let line = if odd == stop { stop } else { memo.line_of(b, odd).max(at) };
            // An odd character earlier in this line counts, too (memo.plain).
            let plain_start = memo.plain;
            if plain_start && line > at {
                // Nothing at the very end is the start of the odd line, which has its own turn.
                if let Some(m) = self.ascii.search(&Input::new(b).range(at..line)).filter(|m| m.start() < line || line == stop) {
                    return Some((m.start(), Self::end(&mut self.longest, b, m.start(), m.end(), line)));
                }
                at = line;
                if at >= stop { return None }
            } else if plain_start && odd == stop {
                // The empty rest of a line.
                let m = self.ascii.search(&Input::new(b).range(at..stop))?;
                return Some((m.start(), m.end()));
            }
            let end = memo.next_nl(b, at).min(stop);
            let (engine, longest) = self.wide();
            if let Some(m) = engine.search(&Input::new(b).range(at..end)) {
                return Some((m.start(), Self::end(longest, b, m.start(), m.end(), end)));
            }
            if end >= stop { return None }
            at = end + 1;
            if at >= stop { return None }
        }
    }

    fn captures(&mut self, line: &[u8], m: (usize, usize), spans: &mut Vec<Option<(usize, usize)>>) {
        let wide = self.wide.is_some() && !line.is_ascii();
        // The groups of exactly this match: it has to reach to its end.
        if self.caps[wide as usize].is_none() {
            let text = if wide { &self.wide.as_ref().unwrap().text } else { &self.text };
            let Ok(e) = build(&format!(r"(?:{text})\z"), wide, self.icase, self.multi) else { return };
            let c = e.create_captures();
            self.caps[wide as usize] = Some((e, c));
        }
        let (e, c) = self.caps[wide as usize].as_mut().unwrap();
        e.search_captures(&Input::new(&line[..m.1]).range(m.0..).anchored(Anchored::Yes), c);
        // A condition on what follows can't be seen there.
        if !c.is_match() { self.ascii_captures(line, m, spans, wide); return }
        spans.extend((0..c.group_len()).map(|g| c.get_group(g).map(|s| (s.start, s.end))));
    }

    fn ascii_captures(&mut self, line: &[u8], m: (usize, usize), spans: &mut Vec<Option<(usize, usize)>>, wide: bool) {
        let e = if wide { &self.wide().0 } else { &self.ascii };
        let mut c = e.create_captures();
        e.search_captures(&Input::new(line).range(m.0..).anchored(Anchored::Yes), &mut c);
        spans.extend((0..c.group_len()).map(|g| c.get_group(g).map(|s| (s.start, s.end))));
    }
}
