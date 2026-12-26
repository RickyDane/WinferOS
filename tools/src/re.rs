//! POSIX patterns as GNU grep and sed read them, for Rust's regex engine. Everything doubtful is `Gnu`.
use crate::tables::{self, T};
use crate::util::Gnu;
use regex_automata::{Anchored, Input, MatchKind, hybrid, meta, util::captures::Captures, util::syntax};
use std::fmt::Write;

#[derive(Clone, Copy, Default)]
pub struct Opts {
    pub extended: bool,
    pub icase: bool,
    pub utf8: bool,
    /// sed: groups are kept, `\n` and the like mean the control characters.
    pub sed: bool,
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
}

#[derive(Default)]
struct Seen {
    /// The ASCII form is right for any text.
    differs: bool,
    /// The first match found may be shorter than the longest one, which POSIX wants.
    order: bool,
    /// A word boundary.
    word: bool,
    /// More than plain characters.
    special: bool,
    groups: usize,
    /// A group that is repeated or lies in an alternative: what it holds afterwards isn't the same everywhere.
    vague_groups: bool,
}

fn class(name: &[u8]) -> Result<(T, &'static str), Gnu> {
    Ok(match name {
        b"alpha" => (tables::ALPHA, "a-zA-Z"),
        b"digit" => (&[(48, 57)], "0-9"),
        b"alnum" => (tables::ALNUM, "a-zA-Z0-9"),
        b"upper" => (tables::UPPER, "A-Z"),
        b"lower" => (tables::LOWER, "a-z"),
        b"punct" => (tables::PUNCT, "!-/:-@\\[-`{-~"),
        b"space" => (tables::SPACE, r"\t\x0b\x0c\r "),
        b"blank" => (tables::BLANK, r"\t "),
        b"graph" => (tables::GRAPH, "!-~"),
        b"print" => (tables::PRINT, " -~"),
        b"cntrl" => (tables::CNTRL, r"\x00-\x09\x0b-\x1f\x7f"),
        b"xdigit" => (&[(48, 57), (65, 70), (97, 102)], "0-9a-fA-F"),
        _ => return Err(Gnu),
    })
}

fn ranges(s: &mut String, t: T) {
    for (a, b) in t {
        let _ = write!(s, r"\x{{{a:x}}}-\x{{{b:x}}}");
    }
}

fn literal(p: &mut Both, c: char, o: &Opts, seen: &mut Seen) {
    if c.is_ascii() {
        if c.is_ascii_alphanumeric() || c == '_' || c == ' ' { p.ascii.push(c); p.wide.push(c) } else { p.add(&format!(r"\x{:02x}", c as u32)) }
        // K and s have relatives outside ASCII.
        if o.icase && o.utf8 && matches!(c, 'k' | 'K' | 's' | 'S') { seen.differs = true }
    } else {
        p.ascii.push_str("(?:");
        for b in c.encode_utf8(&mut [0; 4]).bytes() { let _ = write!(p.ascii, r"\x{b:02x}"); }
        p.ascii.push(')');
        let _ = write!(p.wide, r"\x{{{:x}}}", c as u32);
        if o.icase { seen.differs = true }
    }
}

/// `[...]` from just behind the opening bracket.
fn bracket(s: &[char], i: &mut usize, p: &mut Both, o: &Opts, seen: &mut Seen) -> Result<(), Gnu> {
    let not = s.get(*i) == Some(&'^');
    if not { *i += 1 }
    let (mut a, mut w, mut first) = (String::new(), String::new(), true);
    if s.get(*i) == Some(&':') { return Err(Gnu) }
    loop {
        let c = *s.get(*i).ok_or(Gnu)?;
        *i += 1;
        if c == ']' && !first { break }
        first = false;
        if c == '[' && matches!(s.get(*i), Some('.' | '=')) { return Err(Gnu) }
        if c == '[' && s.get(*i) == Some(&':') {
            let end = (*i + 1..s.len()).find(|&k| s[k] == ':' && s.get(k + 1) == Some(&']')).ok_or(Gnu)?;
            let name: String = s[*i + 1..end].iter().collect();
            // Without regard to case, GNU takes these two for any letter.
            let (t, ascii) = class(if o.icase && matches!(name.as_str(), "upper" | "lower") { b"alpha" } else { name.as_bytes() })?;
            a.push_str(ascii);
            if o.utf8 { ranges(&mut w, t) } else { w.push_str(ascii) }
            if !matches!(name.as_str(), "digit" | "xdigit") { seen.differs = true }
            *i = end + 2;
            continue;
        }
        if c == '\\' && o.sed && s.get(*i).is_some_and(|n| n.is_ascii_alphanumeric()) { return Err(Gnu) }
        if s.get(*i) == Some(&'-') && s.get(*i + 1).is_some_and(|n| *n != ']') {
            let to = s[*i + 1];
            if to == '[' && matches!(s.get(*i + 2), Some('.' | '=' | ':')) { return Err(Gnu) }
            if !c.is_ascii() || !to.is_ascii() || c > to || (c <= '\n' && to >= '\n') { return Err(Gnu) }
            *i += 2;
            let r = format!(r"\x{:02x}-\x{:02x}", c as u32, to as u32);
            a.push_str(&r);
            w.push_str(&r);
            if o.icase { seen.differs = true }
            continue;
        }
        if c.is_ascii() {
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
    if not {
        seen.differs = true;
        p.ascii.push_str(&format!(r"[^\n{a}]"));
        p.wide.push_str(&format!(r"[^\n{w}]"));
    } else {
        if a.is_empty() { p.ascii.push_str(r"[^\x00-\xff]") } else { p.ascii.push_str(&format!("[{a}]")) }
        p.wide.push_str(&format!("[{w}]"));
    }
    Ok(())
}

/// `{n,m}` from just behind the brace: the text for Rust, or `Gnu` if it isn't one.
fn interval(s: &[char], i: &mut usize, extended: bool) -> Result<String, Gnu> {
    let end = (*i..s.len()).find(|&k| s[k] == '}').ok_or(Gnu)?;
    let inner = &s[*i..if extended { end } else { end.checked_sub(1).filter(|k| *k >= *i && s[*k] == '\\').ok_or(Gnu)? }];
    let text: String = inner.iter().collect();
    let num = |t: &str| if t.is_empty() || t.len() > 3 || !t.bytes().all(|b| b.is_ascii_digit()) { Err(Gnu) } else { t.parse::<u32>().map_err(|_| Gnu) };
    *i = end + 1;
    Ok(match text.split_once(',') {
        None => format!("{{{}}}", num(&text)?),
        Some(("", "")) => return Err(Gnu),
        Some((a, "")) => format!("{{{},}}", num(a)?),
        Some((a, b)) => {
            let (a, b) = (if a.is_empty() { 0 } else { num(a)? }, num(b)?);
            if a > b { return Err(Gnu) }
            format!("{{{a},{b}}}")
        }
    })
}

fn translate(src: &str, o: &Opts, p: &mut Both, seen: &mut Seen) -> Result<(), Gnu> {
    let s: Vec<char> = src.chars().collect();
    let mut i = 0;
    // Where the last atom starts in both forms and whether it has a quantifier; none after an anchor or at a start.
    let mut atom: Option<(usize, usize, bool, bool)> = None;
    let mut open: Vec<(usize, usize, bool)> = Vec::new();
    let mut fresh = true;
    while i < s.len() {
        let c = s[i];
        i += 1;
        let escaped = c == '\\';
        let c = if escaped { let c = *s.get(i).ok_or(Gnu)?; i += 1; c } else { c };
        // Both kinds write the same operators, with the backslash the other way round.
        let op = matches!(c, '(' | ')' | '{' | '|' | '+' | '?') && escaped != o.extended;
        let here = (p.ascii.len(), p.wide.len());
        let was_fresh = std::mem::replace(&mut fresh, false);
        if op && c == '(' {
            open.push((here.0, here.1, false));
            seen.groups += 1;
            p.add(if o.sed { "(" } else { "(?:" });
            atom = None;
            fresh = true;
        } else if op && c == ')' {
            let (a, w, _) = open.pop().ok_or(Gnu)?;
            p.add(")");
            atom = Some((a, w, false, true));
        } else if op && c == '|' {
            seen.order = true;
            if seen.groups > 0 || o.sed { seen.vague_groups = true }
            p.add("|");
            atom = None;
            fresh = true;
        } else if (op && matches!(c, '+' | '?' | '{')) || (!escaped && c == '*' && !(was_fresh && !o.extended)) {
            let (a, w, repeated, group) = atom.ok_or(Gnu)?;
            let q = match c { '{' => interval(&s, &mut i, o.extended)?, c => c.to_string() };
            if group { seen.order = true; seen.vague_groups = true }
            // One more behind an interval is an error in some versions.
            if repeated && (o.sed || p.ascii.ends_with('}')) { return Err(Gnu) }
            // GNU has its own idea of a line's start inside of what is repeated.
            if group && p.ascii[a..].replace("[^", "").contains(['^', '$']) { return Err(Gnu) }
            if repeated {
                seen.order = true;
                p.ascii.insert_str(a, "(?:");
                p.wide.insert_str(w, "(?:");
                p.add(")");
            }
            p.add(&q);
            atom = Some((a, w, true, group));
        } else if !escaped && c == '^' && (o.extended || was_fresh) {
            p.add("^");
            atom = None;
            fresh = !o.extended;
        } else if !escaped && c == '$' && (o.extended || i == s.len() || (s[i] == '\\' && matches!(s.get(i + 1), Some(')' | '|')))) {
            p.add("$");
            atom = None;
        } else if !escaped && c == '[' {
            bracket(&s, &mut i, p, o, seen)?;
            atom = Some((here.0, here.1, false, false));
        } else if !escaped && c == '.' {
            p.add(r"[^\n]");
            seen.differs = true;
            atom = Some((here.0, here.1, false, false));
        } else if escaped && matches!(c, 'w' | 'W' | 's' | 'S') {
            let not = c.is_ascii_uppercase();
            let (t, a) = class(if c.eq_ignore_ascii_case(&'w') { b"alnum" } else { b"space" })?;
            let mut w = String::new();
            if o.utf8 { ranges(&mut w, t) } else { w.push_str(a) }
            let more = if c.eq_ignore_ascii_case(&'w') { "_" } else { "" };
            let start = if not { r"[^\n" } else { "[" };
            p.ascii.push_str(&format!("{start}{a}{more}]"));
            p.wide.push_str(&format!("{start}{w}{more}]"));
            seen.differs = true;
            atom = Some((here.0, here.1, false, false));
        } else if escaped && matches!(c, 'b' | 'B' | '<' | '>') {
            p.add(match c { 'b' => r"\b", 'B' => r"\B", '<' => r"\b{start}", _ => r"\b{end}" });
            seen.differs = true;
            seen.word = true;
            atom = None;
        } else if escaped && o.sed && matches!(c, 't') {
            literal(p, '\t', o, seen);
            atom = Some((here.0, here.1, false, false));
        } else if (escaped && (c.is_alphanumeric() || matches!(c, '`' | '\'' | '\n'))) || c == '\n' || c == '\0' {
            return Err(Gnu);
        } else if escaped && c == '}' || (!escaped && o.extended && c == '{') {
            return Err(Gnu);
        } else {
            literal(p, c, o, seen);
            atom = Some((here.0, here.1, false, false));
            continue;
        }
        seen.special = true;
    }
    if open.is_empty() { Ok(()) } else { Err(Gnu) }
}

pub struct Re {
    ascii: meta::Regex,
    wide: Option<Wide>,
    longest: Option<(hybrid::dfa::DFA, hybrid::dfa::Cache)>,
    pub groups: usize,
    pub vague_groups: bool,
    /// May match nothing at all, between two characters.
    pub empty: bool,
    /// Just characters: neither lines nor zero bytes matter.
    pub plain: bool,
    /// For text that isn't plain ASCII the wide form is needed; built when there is some.
    non_ascii_at: usize,
    caps: [Option<Captures>; 2],
}

struct Wide {
    text: String,
    icase: bool,
    longest: bool,
    built: Option<(meta::Regex, Option<(hybrid::dfa::DFA, hybrid::dfa::Cache)>)>,
}

fn syntax(unicode: bool, icase: bool) -> syntax::Config {
    syntax::Config::new().unicode(unicode).utf8(false).multi_line(true).case_insensitive(icase)
}

fn build(p: &str, unicode: bool, icase: bool) -> Result<meta::Regex, Gnu> {
    meta::Regex::builder().configure(meta::Config::new().utf8_empty(false)).syntax(syntax(unicode, icase)).build(p).map_err(|_| Gnu)
}

fn build_longest(p: &str, unicode: bool, icase: bool) -> Result<(hybrid::dfa::DFA, hybrid::dfa::Cache), Gnu> {
    let dfa = hybrid::dfa::DFA::builder()
        .configure(hybrid::dfa::DFA::config().match_kind(MatchKind::All))
        .thompson(regex_automata::nfa::thompson::Config::new().utf8(false))
        .syntax(syntax(unicode, icase)).build(p).map_err(|_| Gnu)?;
    let cache = dfa.create_cache();
    Ok((dfa, cache))
}

impl Clone for Re {
    /// For another thread; the engines keep their working memory per copy.
    fn clone(&self) -> Re {
        Re {
            ascii: self.ascii.clone(),
            wide: self.wide.as_ref().map(|w| Wide { text: w.text.clone(), icase: w.icase, longest: w.longest, built: None }),
            longest: self.longest.as_ref().map(|(d, _)| (d.clone(), d.create_cache())),
            groups: self.groups,
            vague_groups: self.vague_groups,
            empty: self.empty,
            plain: self.plain,
            non_ascii_at: 0,
            caps: [None, None],
        }
    }
}

pub enum Whole { No, Word, Line }

impl Re {
    /// `spans`: it matters where exactly a match ends, not just which lines have one.
    pub fn new(patterns: &[&[u8]], fixed: bool, whole: Whole, spans: bool, o: Opts) -> Result<Re, Gnu> {
        let (mut p, mut seen) = (Both { ascii: String::new(), wide: String::new() }, Seen::default());
        let word = matches!(whole, Whole::Word);
        match &whole {
            Whole::Word => { p.add(r"\b{start-half}(?:"); seen.word = true; seen.differs = true }
            Whole::Line => p.add("^(?:"),
            Whole::No => {}
        }
        for (i, pat) in patterns.iter().enumerate() {
            if i > 0 { p.add("|"); seen.order = true }
            let text: String = if o.utf8 {
                std::str::from_utf8(pat).map_err(|_| Gnu)?.to_owned()
            } else if pat.is_ascii() {
                String::from_utf8(pat.to_vec()).unwrap()
            } else {
                // Without UTF-8 every byte is a character of its own. Only in a plain text that is easy to say.
                if !(fixed || pat.iter().all(|b| b.is_ascii_alphanumeric() || *b >= 0x80 || matches!(b, b' ' | b'-' | b'_' | b':'))) || o.icase { return Err(Gnu) }
                std::str::from_utf8(pat).map_err(|_| Gnu)?.to_owned()
            };
            if fixed { for c in text.chars() { literal(&mut p, c, &o, &mut seen) } } else { translate(&text, &o, &mut p, &mut seen)? }
        }
        match &whole {
            Whole::Word => p.add(r")\b{end-half}"),
            Whole::Line => p.add(")$"),
            Whole::No => {}
        }
        let longest = spans && seen.order;
        let two = o.utf8 && seen.differs;
        if longest && two && seen.word { return Err(Gnu) }
        let ascii = build(&p.ascii, false, o.icase)?;
        let empty = syntax::parse_with(&p.ascii, &syntax(false, o.icase)).map_err(|_| Gnu)?.properties().minimum_len() == Some(0);
        if word && empty { return Err(Gnu) }
        Ok(Re {
            ascii,
            empty,
            plain: !seen.special && !two && matches!(whole, Whole::No),
            longest: if longest { Some(build_longest(&p.ascii, false, o.icase)?) } else { None },
            wide: two.then_some(Wide { text: p.wide, icase: o.icase, longest, built: None }),
            groups: seen.groups,
            vague_groups: seen.vague_groups,
            non_ascii_at: 0,
            caps: [None, None],
        })
    }

    /// Has to be called when the text is another one than at the last search.
    pub fn new_text(&mut self) {
        self.non_ascii_at = 0;
    }

    fn end(longest: &mut Option<(hybrid::dfa::DFA, hybrid::dfa::Cache)>, b: &[u8], start: usize, end: usize, stop: usize) -> usize {
        let Some((dfa, cache)) = longest else { return end };
        dfa.try_search_fwd(cache, &Input::new(b).range(start..stop).anchored(Anchored::Yes)).ok().flatten().map_or(end, |m| m.offset())
    }

    fn wide(&mut self) -> &mut (meta::Regex, Option<(hybrid::dfa::DFA, hybrid::dfa::Cache)>) {
        let w = self.wide.as_mut().unwrap();
        w.built.get_or_insert_with(|| {
            let engine = build(&w.text, true, w.icase);
            let longest = if w.longest { build_longest(&w.text, true, w.icase).ok() } else { None };
            match engine {
                Ok(e) => (e, longest),
                Err(_) => {
                    let _ = crate::util::write_all(2, b"pattern too large\n");
                    unsafe { libc::_exit(2) }
                }
            }
        })
    }

    /// The next match in `b[at..stop]`; `at` is a line's start or behind the last match in the same line.
    #[inline]
    pub fn find(&mut self, b: &[u8], at: usize, stop: usize) -> Option<(usize, usize)> {
        if self.wide.is_none() {
            let m = self.ascii.search(&Input::new(b).range(at..stop))?;
            return Some((m.start(), Self::end(&mut self.longest, b, m.start(), m.end(), stop)));
        }
        let mut at = at;
        loop {
            // Up to the line with the next character outside ASCII the simple form is right.
            if self.non_ascii_at <= at { self.non_ascii_at = crate::util::non_ascii(b, at).unwrap_or(b.len()) }
            let odd = self.non_ascii_at.min(stop);
            let line = if odd == stop { stop } else { memchr::memrchr(b'\n', &b[at..odd]).map_or(at, |i| at + i + 1) };
            // An odd character earlier in this line counts, too.
            let plain_start = at == 0 || b[at - 1] == b'\n' || memchr::memrchr(b'\n', &b[..at]).map_or(&b[..at], |i| &b[i + 1..at]).is_ascii();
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
            let end = memchr::memchr(b'\n', &b[at..stop]).map_or(stop, |i| at + i);
            let (engine, longest) = self.wide();
            if let Some(m) = engine.search(&Input::new(b).range(at..end)) {
                return Some((m.start(), Self::end(longest, b, m.start(), m.end(), end)));
            }
            if end >= stop { return None }
            at = end + 1;
            if at >= stop { return None }
        }
    }

    /// A match in one line; `spans` gets the whole match and its groups.
    pub fn captures(&mut self, line: &[u8], at: usize, spans: &mut Vec<Option<(usize, usize)>>) -> bool {
        let wide = self.wide.is_some() && !line.is_ascii();
        let mut caps = self.caps[wide as usize].take();
        let engine = if wide { &self.wide().0 } else { &self.ascii };
        let c = caps.get_or_insert_with(|| engine.create_captures());
        engine.search_captures(&Input::new(line).range(at..), c);
        spans.clear();
        spans.extend((0..c.group_len()).map(|g| c.get_group(g).map(|s| (s.start, s.end))));
        let found = c.is_match();
        self.caps[wide as usize] = caps;
        found
    }
}
