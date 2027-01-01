//! Perl's patterns (`grep -P`), as Debian's grep has them: `\w`, `\d`, `\s` and `\b` know ASCII only,
//! `\p{…}` and upper and lower case all of Unicode.
//!
//! What needs no looking around and no going back runs on the fast engine, across lines: nothing in
//! such a pattern may fit a newline then. The rest goes to the slow one, line by line.

use super::*;

const WORD: &str = "0-9A-Za-z_";
const REPEAT: &str = "quantifier does not follow a repeatable item";

/// Filled in at the end, as the two engines write them differently. (As characters they become numbers.)
const EDGE: char = '\x01';
const NO_EDGE: char = '\x02';
const BROKEN: char = '\x03';
const DOT: char = '\x04';

/// What a `*` or `+` would do at this place.
#[derive(Clone, Copy, PartialEq, Default)]
enum Before { #[default] Item, Repeat, Finished, Nothing }

#[derive(Default)]
struct Group { body: usize, to: usize, name: String }

/// The groups that keep what they matched; the first one is the whole pattern.
fn groups(p: &[char]) -> Vec<Group> {
    let mut list = vec![Group { body: 0, to: p.len(), name: String::new() }];
    let (mut open, mut i) = (Vec::new(), 0);
    while i < p.len() {
        match p[i] {
            '\\' | '[' => { i = behind(p, i); continue }
            '(' => {
                let (body, keeps, name) = header(p, i);
                open.push(keeps.then_some(list.len()));
                if keeps { list.push(Group { body, to: p.len(), name }) }
                i = body;
                continue;
            }
            ')' => if let Some(Some(n)) = open.pop() { list[n].to = i },
            _ => {}
        }
        i += 1;
    }
    list
}

/// Behind the escape or the set that starts at `i`.
fn behind(p: &[char], mut i: usize) -> usize {
    if p[i] == '\\' {
        if p.get(i + 1) != Some(&'Q') { return (i + 2).min(p.len()) }
        while i < p.len() && !(p[i] == '\\' && p.get(i + 1) == Some(&'E')) { i += 1 }
        return (i + 2).min(p.len());
    }
    i += 1;
    if p.get(i) == Some(&'^') { i += 1 }
    if p.get(i) == Some(&']') { i += 1 }
    while i < p.len() && p[i] != ']' {
        if p[i] == '\\' { i += 1 }
        if p[i.min(p.len() - 1)] == '[' && p.get(i + 1) == Some(&':') { while i < p.len() && p[i] != ']' { i += 1 } }
        i += 1;
    }
    (i + 1).min(p.len())
}

/// For the `(` at `i`: where the text of the group starts, whether it keeps its match, and its name.
fn header(p: &[char], i: usize) -> (usize, bool, String) {
    if p.get(i + 1) == Some(&'*') { return (i + 1, false, String::new()) }
    if p.get(i + 1) != Some(&'?') { return (i + 1, true, String::new()) }
    let at = if p.get(i + 2) == Some(&'P') { i + 3 } else { i + 2 };
    let close = match p.get(at) { Some('<') => '>', Some('\'') => '\'', _ => return (i + 2, false, String::new()) };
    if !p.get(at + 1).is_some_and(|c| c.is_alphabetic() || *c == '_') { return (i + 2, false, String::new()) }
    let name: String = p[at + 1..].iter().take_while(|c| **c != close).collect();
    ((at + 2 + name.chars().count()).min(p.len()), true, name)
}

/// `(?1)`, `(?&name)`, `(?R)`: the number of the group that is meant, and where the call ends.
fn call(p: &[char], i: usize, before: usize, list: &[Group]) -> Result<Option<(usize, usize)>, String> {
    if p.get(i + 1) != Some(&'?') { return Ok(None) }
    let text: String = p[i + 2..].iter().take_while(|c| **c != ')').collect();
    let end = i + 3 + text.chars().count();
    let n = if let Some(name) = text.strip_prefix('&').or(text.strip_prefix("P>")) { list.iter().skip(1).position(|g| g.name == name).map(|n| n + 1) }
        else if text == "R" { Some(0) }
        else if !text.is_empty() && text.trim_start_matches(['+', '-']).bytes().all(|b| b.is_ascii_digit()) && !text.ends_with(['+', '-']) {
            let n: usize = text.trim_start_matches(['+', '-']).parse().unwrap_or(usize::MAX);
            match text.as_bytes()[0] { b'+' => before.checked_add(n), b'-' => (before + 1).checked_sub(n), _ => Some(n) }
        } else { return Ok(None) };
    n.filter(|n| *n < list.len()).map(|n| Some((n, end))).ok_or("reference to non-existent subpattern".into())
}

/// The text `p[from..to]` with the groups that are called put in; those that call themselves so deep only.
fn put_in(p: &[char], list: &[Group], (from, to): (usize, usize), depth: usize, copy: bool, out: &mut String) -> Result<(), String> {
    let mut i = from;
    let mut before = list.iter().skip(1).filter(|g| g.body <= from).count();
    while i < to && out.len() < 200_000 {
        let mut next = i + 1;
        match p[i] {
            '\\' | '[' => next = behind(p, i),
            '(' => if let Some((n, end)) = call(p, i, before, list)? {
                if depth == 0 { out.push_str("(?!)") } else {
                    out.push_str("(?:");
                    put_in(p, list, (list[n].body, list[n].to), depth - 1, true, out)?;
                    out.push(')');
                }
                i = end;
                continue;
            } else {
                let (body, keeps, _) = header(p, i);
                before += keeps as usize;
                if keeps && copy { out.push_str("(?:"); i = body; continue }
                next = body;
            },
            _ => {}
        }
        out.extend(&p[i..next]);
        i = next;
    }
    Ok(())
}

/// Every line that fits `t` (a pattern in the engines' own way of writing) fits this one, too, which needs
/// no looking around: what isn't sure is left out.
fn relaxed(t: &[char], any: &str) -> Option<String> {
    // The end of the group or set that starts at `i`.
    let end = |mut i: usize| {
        let (mut sets, mut depth) = (0, 0);
        loop {
            match *t.get(i)? { '\\' => i += 1, '[' => sets += 1, ']' if sets > 0 => sets -= 1, '(' if sets == 0 => depth += 1, ')' if sets == 0 => depth -= 1, _ => {} }
            if sets == 0 && depth == 0 { return Some(i) }
            i += 1;
        }
    };
    let mut ways = false;
    let mut i = 0;
    while i < t.len() { match t[i] { '\\' => i += 1, '[' | '(' => i = end(i)?, '|' => ways = true, _ => {} } i += 1 }
    let (mut s, mut i, mut repeat) = (String::new(), 0, false);
    while i < t.len() {
        let repeated = std::mem::take(&mut repeat);
        let is = |w: &str| t[i..].iter().take(w.len()).copied().eq(w.chars());
        match t[i] {
            '\\' => { match *t.get(i + 1)? { 'K' => {} 'G' => return None, 'A' => s.push('^'), 'z' => s.push('$'), c => { s.push('\\'); s.push(c) } } i += 2; continue }
            '[' => { let to = end(i)?; s.extend(&t[i..=to]); i = to }
            '(' if is("(?=") || is("(?!") || is("(?<=") || is("(?<!") => {
                let to = end(i)?;
                let from = if t[i + 2] == '<' { i + 4 } else { i + 3 };
                // What has to be right before the start or right behind the end is as good as a part of it.
                let sure = !ways && t[from - 1] == '=' && if t[i + 2] == '<' { i == 0 } else { to + 1 == t.len() };
                s.push_str("(?:");
                if sure { s.push_str(&relaxed(&t[from..to], any)?) }
                s.push(')');
                i = to;
            }
            '(' if is("(?(") => return None,
            '(' if is("(?>") => { s.push_str("(?:"); i += 2 }
            '(' if is("(?:\\") && t.get(i + 4).is_some_and(char::is_ascii_digit) => { s.push_str(any); i = end(i)? }
            '(' if is("(?") => { s.push_str("(?"); i += 1 }
            '{' => { while t[i] != '}' { s.push(t[i]); i += 1 } s.push('}'); repeat = true }
            '+' if repeated => {}
            c @ ('+' | '*' | '?') => { s.push(c); repeat = !repeated }
            c => s.push(c),
        }
        i += 1;
    }
    Some(s)
}

/// Finds the lines that come into question for `t`.
pub fn hint(t: &str, o: &Opts) -> Option<Box<Fast>> {
    let t: Vec<char> = t.chars().collect();
    let f = fast(&relaxed(&t, if o.lines { r"(?:[^\n]*)" } else { "(?s:.*)" })?, Whole::No, true, o)?;
    // If nothing is sure, it's of no use.
    (!f.ascii.is_match("")).then(|| Box::new(f))
}

/// `differs`: a line that isn't ASCII makes a difference.
fn fast(t: &str, whole: Whole, differs: bool, o: &Opts) -> Option<Fast> {
    let t = t.replace(EDGE, r"(?-u:\b)").replace(NO_EDGE, r"(?-u:\B)").replace(BROKEN, "").replace(DOT, ".");
    let t = match whole { Whole::Word => format!(r"(?-u:\b{{start-half}})(?:{t})(?-u:\b{{end-half}})"), Whole::Line => format!("^(?:{t})$"), Whole::No => t };
    let multi = o.lines || o.multi;
    // The simple form does for plain ASCII; it can't have everything.
    let (ascii, both) = match build(&t, false, o.icase, multi) { Ok(e) => (e, o.utf8 && differs), Err(_) if o.utf8 => (build(&t, true, o.icase, multi).ok()?, false), Err(_) => return None };
    let wide = both.then(|| Wide { text: t.clone(), longest: false, built: None });
    Some(Fast { ascii, longest: None, wide, text: t, icase: o.icase, multi, non_ascii_at: 0, caps: [None, None] })
}

impl Re {
    pub fn perl(p: &[u8], whole: Whole, o: Opts) -> Result<Re, String> {
        // In the C locale every byte is a character.
        let p: Vec<char> = if o.utf8 { std::str::from_utf8(p).map_err(|_| "the -P option needs a valid pattern")?.chars().collect() } else { p.iter().map(|b| *b as char).collect() };
        let p = p.strip_prefix(&['(', '*', 'U', 'T', 'F', ')']).unwrap_or(&p);
        let list = groups(p);
        let mut text = String::new();
        for depth in [16, 10, 6, 3] {
            text.clear();
            put_in(p, &list, (0, p.len()), depth, false, &mut text)?;
            if text.len() < 200_000 { break }
        }
        let space = if o.utf8 { r"\x20\t\xa0\x{1680}\x{180e}\x{2000}-\x{200a}\x{202f}\x{205f}\x{3000}" } else { r"\x20\t\xa0" };
        let nl = if o.lines { r"\n" } else { "" };
        let not_in = format!("^{nl}{BROKEN}");
        let breaks = [r"\x0b-\r\x85", if o.utf8 { r"\x{2028}\x{2029}" } else { "" }].concat();
        let literal = |t: &mut String, c: char| match c {
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' | '#' | '&' | '-' | '~' => { t.push('\\'); t.push(c) }
            c if c <= ' ' || !o.utf8 && c >= '\x7f' => { let _ = write!(t, r"\x{:02x}", c as u32); }
            c => t.push(c),
        };
        let (mut t, mut it) = (String::new(), text.chars().peekable());
        // The open set: where it starts, whether it's negated, may have a newline in it or characters of its own.
        let mut set: Option<(usize, bool)> = None;
        let (mut low, mut own, mut classes) = (false, false, false);
        // Whether the slow engine is needed, and a line that isn't ASCII makes a difference.
        let (mut slow, mut differs) = (false, o.icase);
        let (mut state, mut kept) = (Before::Nothing, 0);
        // What flags in the pattern say: `.` is really everything, `#` starts a remark.
        let (mut all, mut some_all, mut remarks) = (false, false, false);
        while let Some(c) = it.next() {
            let last = std::mem::take(&mut state);
            // A class: its characters, whether all others are meant.
            let mut class_of = |t: &mut String, chars: &str, not: bool| {
                differs |= not || chars.contains(r"\xa0") || chars.contains(r"\x85");
                classes = true;
                let _ = match (set.is_some(), not) {
                    (true, false) => write!(t, "{chars}"),
                    (true, true) => write!(t, "[{not_in}{chars}]"),
                    (false, _) => write!(t, "(?-i:[{}{chars}])", if not { &not_in } else { "" }),
                };
            };
            match c {
                '\\' => match it.next().ok_or("\\ at end of pattern")? {
                    'Q' => while let Some(c) = it.next() { if c == '\\' && it.peek() == Some(&'E') { it.next(); break } own = true; differs |= !c.is_ascii(); literal(&mut t, c) },
                    'E' => state = last,
                    'w' => class_of(&mut t, WORD, false), 'W' => class_of(&mut t, WORD, true),
                    'd' => class_of(&mut t, "0-9", false), 'D' => class_of(&mut t, "0-9", true),
                    's' => class_of(&mut t, if o.lines { r"\x20\t\x0b-\r" } else { r"\x20\t-\r" }, false), 'S' => class_of(&mut t, r"\x20\t-\r", true),
                    'h' => class_of(&mut t, space, false), 'H' => class_of(&mut t, space, true),
                    'v' => class_of(&mut t, &[if o.lines { "" } else { r"\n" }, &breaks].concat(), false), 'V' => class_of(&mut t, &[r"\n", &breaks].concat(), true),
                    'N' if it.peek() != Some(&'{') => class_of(&mut t, if o.lines { "" } else { r"\n" }, true),
                    'R' => { slow = true; differs = true; let _ = write!(t, r"(?>\r\n|[\n{breaks}])"); }
                    'X' => { slow = true; differs = true; if o.utf8 { let _ = write!(t, r"(?>\r\n|[^\p{{M}}{BROKEN}]\p{{M}}*|\p{{M}}+)"); } else { t.push_str(r"(?>\r\n|(?s:.))") } }
                    'b' if set.is_some() => t.push_str(r"\x08"),
                    'b' => { state = Before::Nothing; t.push(EDGE) } 'B' => { state = Before::Nothing; t.push(NO_EDGE) }
                    'Z' => { slow = true; t.push_str(r"(?=\n?\z)") }
                    c @ ('A' | 'z' | 'G' | 'K') if set.is_none() => { slow = true; state = Before::Nothing; t.push('\\'); t.push(c) }
                    'e' => t.push_str(r"\x1b"), 'a' => t.push_str(r"\x07"),
                    'n' => { if set.is_some() { low = true } else { slow |= o.lines } t.push_str(r"\n") }
                    c @ ('t' | 'r' | 'f') => { t.push('\\'); t.push(c) }
                    c @ ('p' | 'P') => {
                        let mut name = String::new();
                        match it.next() { Some('{') => name.extend(it.by_ref().take_while(|c| *c != '}')), Some(c) => name.push(c), None => return Err("malformed \\P or \\p sequence".into()) }
                        let not = (c == 'P') != name.starts_with('^');
                        let name = match name.trim_start_matches('^') { "L&" => r"\p{Lu}\p{Ll}\p{Lt}".into(), "Any" => { low = true; slow |= o.lines && set.is_none(); r"\x00-\x{10ffff}".into() } name => format!(r"\p{{{name}}}") };
                        slow |= !o.utf8;
                        differs = true;
                        let _ = write!(t, "[{}{name}]", if not { &not_in } else { "" });
                    }
                    // What group 1 matched, once more: `\1`, `\g1`, `\g{-1}`, `\k<name>`.
                    c @ ('1'..='9' | 'g' | 'k') if set.is_none() && !(c < '8' && it.peek().is_some_and(char::is_ascii_digit) && it.clone().take_while(char::is_ascii_digit).fold(c as usize - 48, |n, d| n.saturating_mul(10) + d as usize - 48) >= list.len()) => {
                        let mut name = String::new();
                        let close = match it.peek() { Some('{') => '}', Some('<') => '>', Some('\'') => '\'', _ => ' ' };
                        if c.is_ascii_digit() { name.push(c); while let Some(d) = it.next_if(char::is_ascii_digit) { name.push(d) } }
                        else if close != ' ' { it.next(); name.extend(it.by_ref().take_while(|c| *c != close)) }
                        else { while let Some(d) = it.next_if(|d| d.is_ascii_digit() || *d == '-') { name.push(d) } }
                        let name = name.trim();
                        let n = match name.parse::<isize>() { Ok(n) if n < 0 => kept + 1 + n, Ok(n) => n, Err(_) => list.iter().skip(1).position(|g| g.name == name).map_or(0, |n| n as isize + 1) };
                        if n < 1 || n as usize >= list.len() { return Err("reference to non-existent subpattern".into()) }
                        slow = true;
                        let _ = write!(t, r"(?:\{n})");
                    }
                    // A character by its number.
                    c @ ('x' | 'o' | 'c' | 'N' | '0'..='7') => {
                        let brace = it.peek() == Some(&'{');
                        let n = match c {
                            'c' => it.next().filter(char::is_ascii).ok_or("\\c at end of pattern")?.to_ascii_uppercase() as u32 ^ 0x40,
                            'x' | 'o' | 'N' if brace => {
                                it.next();
                                let n: String = it.by_ref().take_while(|c| *c != '}').collect();
                                let n = if c == 'N' { n.strip_prefix("U+").filter(|_| o.utf8).ok_or("PCRE2 does not support \\F, \\L, \\l, \\N{name}, \\U, or \\u")? } else { n.trim() };
                                u32::from_str_radix(n, if c == 'o' { 8 } else { 16 }).map_err(|_| "non-hex character in \\x{} (closing brace missing?)")?
                            }
                            'o' => return Err("missing opening brace after \\o".into()),
                            _ => {
                                let (base, most) = if c == 'x' { (16, 2) } else { (8, 2) };
                                let mut n = c.to_digit(8).unwrap_or(0);
                                for _ in 0..most { let Some(d) = it.peek().and_then(|c| c.to_digit(base)) else { break }; n = n * base + d; it.next(); }
                                n
                            }
                        };
                        if n > if o.utf8 { 0x10ffff } else { 0xff } { return Err("character code point value in \\x{} or \\o{} is too large".into()) }
                        if set.is_some() { low = true } else { slow |= o.lines && n == 10 }
                        own = true;
                        differs |= n > 0x7f;
                        let _ = if n < 0x100 { write!(t, r"\x{n:02x}") } else { write!(t, r"\x{{{n:x}}}") };
                    }
                    c if !c.is_ascii_alphanumeric() => { own = true; differs |= !c.is_ascii(); literal(&mut t, c) }
                    'F' | 'L' | 'l' | 'U' | 'u' => return Err("PCRE2 does not support \\F, \\L, \\l, \\N{name}, \\U, or \\u".into()),
                    _ => return Err("unrecognized character follows \\".into()),
                },
                '(' if set.is_none() => {
                    state = Before::Nothing;
                    t.push('(');
                    match it.peek() { Some('*') => return Err("(*VERB) not recognized or malformed".into()), Some('?') => { it.next(); } _ => { kept += 1; continue } }
                    let rest: Vec<char> = ['(', '?'].into_iter().chain(it.clone()).collect();
                    if rest.get(2) == Some(&'#') { t.pop(); state = last; for c in it.by_ref() { if c == ')' { break } } continue }
                    // (The numbers of groups in `(?|…|…)` matter only for what refers to them.)
                    if rest.get(2) == Some(&'|') { it.next(); t.push_str("?:"); continue }
                    if rest.get(2..4) == Some(&['P', '=']) {
                        let name: String = it.by_ref().take_while(|c| *c != ')').skip(2).collect();
                        let n = list.iter().skip(1).position(|g| g.name == name).ok_or("reference to non-existent subpattern")? + 1;
                        slow = true;
                        state = Before::Item;
                        let _ = write!(t, r"?:\{n})");
                        continue;
                    }
                    let (body, keeps, _) = header(&rest, 0);
                    if keeps { for _ in 2..body { it.next(); } kept += 1; continue }
                    t.push('?');
                    let flags: String = it.clone().take_while(|c| !matches!(c, ')' | ':')).collect();
                    if flags.is_empty() && it.peek() == Some(&')') { t.push(':'); continue }
                    if flags.chars().all(|c| matches!(c, 'i' | 'm' | 's' | 'x' | '-')) {
                        for _ in 0..flags.len() { it.next(); }
                        let on = flags.split('-').next().unwrap();
                        differs |= !flags.is_empty();
                        if flags.contains('s') { slow |= o.lines; some_all = true; all |= t == "(?" && on.contains('s') }
                        remarks |= on.contains('x');
                        t.push_str(&flags);
                        if it.next_if_eq(&':').is_some() { t.push(':') }
                    } else { slow = true; for c in ['<', '=', '!', '>'] { if it.next_if_eq(&c).is_some() { t.push(c) } } }
                }
                '|' if set.is_none() => { state = Before::Nothing; t.push(c) }
                // (`$` isn't in front of a newline at the end with `-z`: grep wants it so.)
                '^' | '$' if set.is_none() => { state = Before::Nothing; t.push(c) }
                '?' | '+' if set.is_none() && last == Before::Repeat => { state = Before::Finished; slow |= c == '+'; t.push(c) }
                '+' | '*' | '?' if set.is_none() => { if last != Before::Item { return Err(REPEAT.into()) } state = Before::Repeat; t.push(c) }
                '.' if set.is_none() => { differs = true; t.push(DOT) }
                '{' if set.is_none() => {
                    // `{2}`, `{2,}`, `{2,3}` and `{,3}`, with blanks if one likes; else a character like others.
                    let inner: String = it.clone().take_while(|c| *c != '}').collect();
                    let ends: Vec<&str> = inner.split(',').map(|n| n.trim_matches([' ', '\t'])).collect();
                    let fits = it.clone().any(|c| c == '}') && ends.len() < 3 && ends.iter().any(|n| !n.is_empty()) && ends.iter().all(|n| n.bytes().all(|b| b.is_ascii_digit()));
                    if !fits { t.push_str("\\{"); continue }
                    if last != Before::Item { return Err(REPEAT.into()) }
                    if ends.iter().any(|n| n.len() > 5 || n.parse().is_ok_and(|n: u32| n > 65535)) { return Err("number too big in {} quantifier".into()) }
                    for _ in 0..=inner.chars().count() { it.next(); }
                    state = Before::Repeat;
                    let _ = match ends[..] { [n] => write!(t, "{{{n}}}"), [a, b] => write!(t, "{{{},{b}}}", if a.is_empty() { "0" } else { a }), _ => unreachable!() };
                }
                '[' if set.is_none() => {
                    let not = it.next_if_eq(&'^').is_some();
                    set = Some((t.len(), not));
                    (low, own, classes) = (false, false, false);
                    differs |= not;
                    t.push('[');
                    if not { t.push_str(&not_in) }
                    if it.next_if_eq(&']').is_some() { own = true; t.push_str("\\]") }
                }
                '[' => if it.peek() == Some(&':') {
                    let name: String = it.by_ref().take_while(|c| *c != ']').collect();
                    if class(name.trim_matches(':').trim_start_matches('^')).is_none() && !name.contains("word") { return Err("unknown POSIX class name".into()) }
                    low |= name.contains('^') || name.contains("space") || name.contains("cntrl");
                    differs |= name.contains('^');
                    // Upper case is lower case, too, if case doesn't matter.
                    own |= name.contains("upper") || name.contains("lower");
                    classes = true;
                    let _ = write!(t, "[{name}]");
                } else if matches!(it.peek(), Some('.' | '=')) { return Err("POSIX collating elements are not supported".into()) } else { t.push_str("\\[") },
                ']' if set.is_some() => {
                    let (from, not) = set.take().unwrap();
                    t.push(']');
                    if low && !not && o.lines { t.insert(from, '['); t.push_str(r"&&[^\n]]") }
                    // The Kelvin sign is a `k`, but no letter of `\w`.
                    if classes && !own { t.insert_str(from, "(?-i:"); t.push(')') }
                }
                '-' if set.is_some() => t.push(c),
                c if set.is_some() => { own = true; differs |= !c.is_ascii(); literal(&mut t, c) }
                c if c.is_ascii() && c > DOT => t.push(c),
                c => { differs = true; literal(&mut t, c) }
            }
        }
        if set.is_some() { return Err("missing terminating ] for character class".into()) }
        if remarks { t.push('\n') }
        let o = Opts { multi: false, ..o };
        if !slow && let Some(f) = fast(&t, whole, differs, &o) { return Ok(Re { kind: Kind::Fast(Box::new(f)), groups: 0, plain: false, counted: false, lines: o.lines, warnings: Vec::new(), memo: Memo::default() }) }
        let hint = if remarks || some_all && o.lines { None } else { hint(&t, &o) };
        // Nothing fits a byte that isn't text.
        let broken = if o.utf8 { r"\x{10ff80}-\x{10ffff}" } else { "" };
        let dot = match (all, some_all) { _ if !o.utf8 => ".".into(), (true, _) => format!("[^{broken}]"), (_, true) => ".".into(), _ => format!(r"[^\n{broken}]") };
        let t = t.replace(EDGE, &format!("(?:(?<=[{WORD}])(?![{WORD}])|(?<![{WORD}])(?=[{WORD}]))")).replace(NO_EDGE, &format!("(?:(?<=[{WORD}])(?=[{WORD}])|(?<![{WORD}])(?![{WORD}]))"))
            .replace(BROKEN, broken).replace(DOT, &dot);
        let t = match whole { Whole::Word => format!("(?<![{WORD}])(?:{t})(?![{WORD}])"), Whole::Line => format!("^(?:{t})$"), Whole::No => t };
        Ok(Re { kind: Kind::Back(vec![Self::back(&t, &o)?], if o.utf8 { RAW } else { 0 }, hint), groups: 0, plain: false, counted: false, lines: o.lines, warnings: Vec::new(), memo: Memo::default() })
    }
}
