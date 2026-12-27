//! sed: the script is read into a list of commands (this file), and `run` goes through them for every line.
use crate::opts::{self, L};
use crate::re::{Opts, Re, Whole};
use crate::util::*;
use memchr::{memchr, memchr_iter};
use std::collections::HashMap;

/// A pattern's number, or none: the last one used.
type Pattern = Option<usize>;

enum Addr {
    Line(u64),
    /// `first~step`
    Step(u64, u64),
    Last,
    Re(Pattern),
    /// `+N` and `~N`, only as the second one.
    Plus(u64),
    Multiple(u64),
}

#[derive(Clone, Copy, PartialEq)]
enum Range { Idle, Inside, Over }

/// Where output goes: the usual way, or a file's number.
type Dest = Option<usize>;

enum Do {
    /// `{`, with the place behind its `}`.
    Block(usize),
    Nothing,
    Number,
    Append(Vec<u8>),
    Insert(Vec<u8>),
    Change(Vec<u8>),
    Jump(usize),
    IfReplaced(usize),
    IfNot(usize),
    Delete,
    DeleteFirst,
    Execute(Vec<u8>),
    Name,
    Get,
    GetMore,
    Hold,
    HoldMore,
    Swap,
    List(Option<usize>),
    Next,
    NextMore,
    Print,
    PrintFirst,
    /// With the exit code, and whether the line is printed.
    Quit(i32, bool),
    Read(Vec<u8>),
    /// `0r`: the file comes in front of the line.
    ReadNow(Vec<u8>),
    ReadLine(usize),
    Write(Dest),
    WriteFirst(Dest),
    Replace(Box<Replace>),
    Translate(Box<Translate>),
    Empty,
}

struct Replace { re: Pattern, with: Vec<Part>, most: usize, posix: bool, all: bool, nth: u64, print: u8, run: bool, file: Option<Dest> }

#[derive(Clone, Copy, PartialEq)]
enum Case { AsIs, Upper, Lower }

enum Part {
    Text(Vec<u8>),
    Group(usize),
    Case(Case),
    /// Only the next character: upper case or lower case.
    One(Case),
}

struct Translate { bytes: [u8; 256], chars: HashMap<Vec<u8>, Vec<u8>> }

struct Cmd {
    from: Option<Addr>,
    to: Option<Addr>,
    not: bool,
    act: Do,
    range: Range,
    end: u64,
}

struct Parser {
    s: Vec<u8>,
    i: usize,
    /// Its number for `-e`, or the file.
    from: Result<usize, &'static [u8]>,
    o: Opts,
    /// `--posix`: nothing that is GNU's own.
    posix: bool,
    /// That, or POSIXLY_CORRECT: only what POSIX wants otherwise is different.
    strict: bool,
    sandbox: bool,
    silent: bool,
    spans: bool,
    eol: u8,
    cmds: Vec<Cmd>,
    res: Vec<Re>,
    /// The open blocks, and which part of the script each one is from.
    blocks: Vec<(usize, Result<usize, &'static [u8]>)>,
    labels: HashMap<Vec<u8>, usize>,
    jumps: Vec<(usize, Vec<u8>)>,
    /// Text that goes on in the next `-e`: what there is of it.
    open_text: Option<Vec<Vec<u8>>>,
    outs: Vec<(Vec<u8>, Output)>,
    ins: Vec<(Vec<u8>, Option<Reader>)>,
}

struct Output { out: Out, missing: bool, own: bool, eol: u8 }

/// The new version of the file that is being changed: it mustn't stay behind.
static TEMP: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);

fn stop(code: i32, what: impl AsRef<[u8]>) -> ! {
    if let Some(t) = TEMP.lock().unwrap().take() { unsafe { libc::unlink(cstr(&t).as_ptr()) }; }
    die(code, what)
}

thread_local! {
    /// What standard output still has to get if the program ends in the middle.
    static MAIN: std::cell::Cell<*mut Out> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

/// Ends because of something in the script that only shows while it runs: what was printed before still comes out.
fn late(what: String) -> ! {
    let out = MAIN.get();
    warn(what);
    if !out.is_null() { unsafe { (*out).flush() } }
    if let Some(t) = TEMP.lock().unwrap().take() { unsafe { libc::unlink(cstr(&t).as_ptr()) }; }
    unsafe { libc::exit(1) }
}

struct Reader { f: In, buf: Vec<u8>, at: usize }

fn space(b: u8) -> bool {
    matches!(b, b' ' | 9..=13)
}

impl Parser {
    fn error(&self, what: impl AsRef<str>) -> ! {
        match self.from {
            Ok(n) => die(1, format!("-e expression #{n}, char {}: {}", self.i, what.as_ref())),
            Err(name) => die(1, [b"file ", name, format!(" line {}: {}", memchr_iter(b'\n', &self.s[..self.i]).count() + 1, what.as_ref()).as_bytes()].concat()),
        }
    }
    fn get(&mut self) -> Option<u8> {
        let c = self.s.get(self.i).copied();
        self.i += c.is_some() as usize;
        c
    }
    fn back(&mut self, c: Option<u8>) {
        self.i -= c.is_some() as usize;
    }
    fn nonblank(&mut self) -> Option<u8> {
        loop { match self.get() { Some(b' ' | b'\t') => {} c => return c } }
    }
    fn number(&mut self, first: Option<u8>) -> u64 {
        let Some(d @ b'0'..=b'9') = first else { self.back(first); return 0 };
        let mut n = (d - b'0') as u64;
        while let Some(d @ b'0'..=b'9') = self.s.get(self.i) { n = n.saturating_mul(10).saturating_add((d - b'0') as u64); self.i += 1 }
        n
    }
    fn end(&mut self) {
        match self.nonblank() {
            c @ Some(b'}' | b'#') => self.back(c),
            None | Some(b'\n' | b';') => {}
            _ => self.error("extra characters after command"),
        }
    }
    /// Up to the next `by` without a backslash.
    fn until(&mut self, by: u8, regex: bool) -> Option<Vec<u8>> {
        if by >= 0x80 { self.error("delimiter character is not a single-byte character") }
        if by == b'\n' || by == b'\\' { return None }
        let mut t = Vec::new();
        loop {
            let mut c = self.get()?;
            if c == by { return Some(t) }
            if c == b'\n' { self.i -= 1; return None }
            if c == b'[' && regex {
                t.push(c);
                self.bracket(&mut t)?;
                continue;
            }
            if c == b'\\' {
                c = self.get()?;
                if c == b'n' && regex && by != b'n' { c = b'\n' } else if c == by && regex {
                    // Only the backslash goes: `s|a\|b|x|` with `-E` has two alternatives.
                } else if c != b'\n' && (c != by || c == b'&') { t.push(b'\\') }
            }
            t.push(c);
        }
    }
    /// The rest of `[...]`, where the separator is a character like others. None if it has no end.
    fn bracket(&mut self, t: &mut Vec<u8>) -> Option<()> {
        let mut first = true;
        // Inside of `[:x:]` and the like: the character in front of its end.
        let mut inner = None;
        loop {
            let c = self.get()?;
            if c == b'\n' { self.i -= 1; return None }
            let next = self.s.get(self.i).copied();
            t.push(c);
            if let Some(k) = inner {
                if c == k && next == Some(b']') { t.push(b']'); self.i += 1; inner = None }
                continue;
            }
            match c {
                b'^' if first && t[t.len() - 2] == b'[' => continue,
                b']' if !first => return Some(()),
                b'[' if matches!(next, Some(b'.' | b':' | b'=')) => { inner = next; t.push(next?); self.i += 1 }
                b'\\' if next == Some(b'n') => { t.pop(); t.push(b'\n'); self.i += 1 }
                _ => {}
            }
            first = false;
        }
    }
    fn pattern(&mut self, p: &[u8], icase: bool, multi: bool, spans: bool) -> Pattern {
        if p.is_empty() {
            if icase || multi { self.error("cannot specify modifiers on empty regexp") }
            return None;
        }
        match Re::new(&[p], false, Whole::No, spans || self.spans, Opts { icase, multi, ..self.o }) {
            Ok(mut re) => { re.counted = spans; self.res.push(re) }
            Err(e) if e == crate::re::CLASS => stop(4, e),
            Err(e) => self.error(e),
        }
        Some(self.res.len() - 1)
    }
    fn addr(&mut self, c: Option<u8>) -> Option<Addr> {
        Some(match c? {
            c @ (b'/' | b'\\') => {
                let by = if c == b'\\' { self.get() } else { Some(c) };
                let Some(p) = by.and_then(|by| self.until(by, true)) else { self.error("unterminated address regex") };
                let (mut icase, mut multi) = (false, false);
                loop { match self.nonblank() { Some(b'I') if !self.posix => icase = true, Some(b'M') if !self.posix => multi = true, c => { self.back(c); break } } }
                Addr::Re(self.pattern(&p, icase, multi, false))
            }
            c @ b'0'..=b'9' => {
                let n = self.number(Some(c));
                match self.nonblank() {
                    Some(b'~') if !self.posix => { let c = self.nonblank(); match self.number(c) { 0 => Addr::Line(n), step => Addr::Step(n, step) } }
                    c => { self.back(c); Addr::Line(n) }
                }
            }
            c @ (b'+' | b'~') if !self.posix => {
                let d = self.nonblank();
                if !d.is_some_and(|d| d.is_ascii_digit()) { self.error("expected number") }
                let n = self.number(d);
                if c == b'+' { Addr::Plus(n) } else { Addr::Multiple(n) }
            }
            b'$' => Addr::Last,
            _ => return None,
        })
    }
    fn word(&mut self) -> Vec<u8> {
        let mut c = self.nonblank();
        let mut w = Vec::new();
        while let Some(b) = c {
            if space(b) || matches!(b, b';' | b'}' | b'#') { self.back(c); break }
            w.push(b);
            c = self.get();
        }
        w
    }
    fn file_name(&mut self) -> Vec<u8> {
        if self.sandbox { self.error("e/r/w commands disabled in sandbox mode") }
        let c = self.nonblank();
        self.back(c);
        let end = memchr(b'\n', &self.s[self.i..]).map_or(self.s.len(), |e| self.i + e);
        let name = self.s[self.i..end].to_vec();
        self.i = (end + 1).min(self.s.len());
        if name.is_empty() { self.error("missing filename in r/R/w/W commands") }
        name
    }
    fn output(&mut self) -> Dest {
        let name = self.file_name();
        if name == b"/dev/stdout" && !self.strict { return None }
        if let Some(i) = self.outs.iter().position(|o| o.0 == name) { return Some(i) }
        let (fd, own) = if name == b"/dev/stderr" { (2, false) } else {
            (create(&name).unwrap_or_else(|e| die(4, [b"couldn't open file ", &name[..], b": ", error_text(e).as_bytes()].concat())), true)
        };
        self.outs.push((name, Output { out: Out::to(fd, 4), missing: false, own, eol: self.eol }));
        Some(self.outs.len() - 1)
    }
    /// The text of `a`, `i`, `c` and `e`; None if the next `-e` has more of it.
    fn text(&mut self, t: &mut Vec<u8>) -> bool {
        loop {
            match self.get() {
                None | Some(b'\n') => break,
                Some(b'\\') => match self.get() {
                    None => return false,
                    Some(c) => { t.push(b'\\'); t.push(c) }
                },
                Some(c) => t.push(c),
            }
        }
        true
    }
    /// As `escape_code`, with what may stand behind `\c`.
    fn escape(&self, s: &[u8]) -> Option<(u8, usize)> {
        match s {
            [b'c', b'\\', b'\\', ..] => Some((0x1c, 3)),
            [b'c', b'\\', ..] => self.error("recursive escaping after \\c not allowed"),
            s => escape_code(s),
        }
    }
    /// Takes the backslashes out.
    fn plain_text(&self, t: &[u8], end: u8) -> Vec<u8> {
        let (mut v, mut i) = (Vec::new(), 0);
        while i < t.len() {
            if t[i] == b'\\' && i + 1 < t.len() {
                if t[i + 1] == b'n' && i > 0 { v.push(b'\n'); i += 2; continue }
                if let Some((c, n)) = self.escape(&t[i + 1..]) { v.push(c); i += 1 + n; continue }
                i += 1;
            }
            v.push(t[i]);
            i += 1;
        }
        v.push(end);
        v
    }
    fn set_text(&mut self, t: &[u8]) {
        // With `-z` the text of `i` and `c` ends as lines do, that of `a` doesn't.
        let end = if matches!(self.cmds.last().unwrap().act, Do::Insert(_) | Do::Change(_)) { self.eol } else { b'\n' };
        let v = self.plain_text(t, end);
        match &mut self.cmds.last_mut().unwrap().act { Do::Append(x) | Do::Insert(x) | Do::Change(x) | Do::Execute(x) => *x = v, _ => {} }
    }
    fn replace(&mut self) -> Replace {
        const OPEN: &str = "unterminated `s' command";
        let Some(by) = self.get() else { self.error(OPEN) };
        let Some(p) = self.until(by, true) else { self.error(OPEN) };
        let Some(w) = self.until(by, false) else { self.error(OPEN) };
        let (mut with, mut text, mut most, mut i) = (Vec::new(), Vec::new(), 0, 0);
        while i < w.len() {
            let c = w[i];
            i += 1;
            let part = match c {
                b'&' => Part::Group(0),
                b'\\' if i < w.len() => {
                    let n = w[i];
                    i += 1;
                    match n {
                        b'0'..=b'9' => Part::Group((n - b'0') as usize),
                        b'U' | b'L' | b'E' | b'u' | b'l' if self.posix => { text.push(n); continue }
                        b'U' => Part::Case(Case::Upper), b'L' => Part::Case(Case::Lower), b'E' => Part::Case(Case::AsIs),
                        b'u' => Part::One(Case::Upper), b'l' => Part::One(Case::Lower),
                        b'n' => { text.push(b'\n'); continue }
                        b'c' if i == w.len() => { text.push(b'\\'); continue }
                        _ => {
                            if let Some((c, n)) = self.escape(&w[i - 1..]) { text.push(c); i += n - 1 } else { text.push(n) }
                            continue;
                        }
                    }
                }
                c => { text.push(c); continue }
            };
            if !text.is_empty() { with.push(Part::Text(std::mem::take(&mut text))) }
            if let Part::Group(g) = part { most = most.max(g) }
            with.push(part);
        }
        if !text.is_empty() { with.push(Part::Text(text)) }
        let mut r = Replace { re: None, with, most, posix: self.strict, all: false, nth: 0, print: 0, run: false, file: None };
        let (mut icase, mut multi) = (false, false);
        loop {
            match self.get() {
                Some(b'i' | b'I') if !self.posix => icase = true,
                Some(b'm' | b'M') if !self.posix => multi = true,
                Some(b'e') if !self.posix => r.run = true,
                Some(b'p') => { if r.print > 0 { self.error("multiple `p' options to `s' command") } r.print = 1 + r.run as u8 }
                Some(b'g') => { if r.all { self.error("multiple `g' options to `s' command") } r.all = true }
                Some(b'w') => { r.file = Some(self.output()); break }
                c @ Some(b'0'..=b'9') => {
                    if r.nth > 0 { self.error("multiple number options to `s' command") }
                    r.nth = self.number(c);
                    if r.nth == 0 { self.error("number option to `s' command may not be zero") }
                }
                c @ Some(b'}' | b'#') => { self.back(c); break }
                None | Some(b'\n' | b';') => break,
                Some(b' ' | b'\t') => {}
                Some(b'\r') if self.get() == Some(b'\n') => break,
                _ => self.error("unknown option to `s'"),
            }
        }
        r.re = self.pattern(&p, icase, multi, true);
        if !self.strict && let Some(re) = r.re && most > self.res[re].groups { self.error(format!("invalid reference \\{most} on `s' command's RHS")) }
        if r.run && self.sandbox { self.error("e/r/w commands disabled in sandbox mode") }
        r.nth = r.nth.max(1);
        r
    }
    fn translate(&mut self) -> Translate {
        const OPEN: &str = "unterminated `y' command";
        let Some(by) = self.get() else { self.error(OPEN) };
        let Some(a) = self.until(by, false) else { self.error(OPEN) };
        let Some(b) = self.until(by, false) else { self.error(OPEN) };
        let take = |t: &[u8]| {
            let (mut v, mut i) = (Vec::new(), 0);
            while i < t.len() {
                if t[i] == b'\\' && i + 1 < t.len() {
                    match t[i + 1] {
                        b'\\' => { v.push(b"\\".to_vec()); i += 2; continue }
                        b'n' => { v.push(b"\n".to_vec()); i += 2; continue }
                        _ => if let Some((c, n)) = self.escape(&t[i + 1..]) { v.push(vec![c]); i += 1 + n; continue } else { v.push(b"\\".to_vec()); i += 1; continue },
                    }
                }
                let n = char_len(t, i);
                v.push(t[i..i + n].to_vec());
                i += n;
            }
            v
        };
        let (a, b) = (take(&a), take(&b));
        if a.len() != b.len() { self.error("strings for `y' command are different lengths") }
        let mut t = Translate { bytes: std::array::from_fn(|i| i as u8), chars: HashMap::new() };
        let mut seen = std::collections::HashSet::new();
        for (x, y) in a.into_iter().zip(b) {
            if !seen.insert(x.clone()) { continue }
            if x.len() == 1 && y.len() == 1 { t.bytes[x[0] as usize] = y[0] } else { t.chars.insert(x, y); }
        }
        self.end();
        t
    }
    fn parse(&mut self, s: Vec<u8>, from: Result<usize, &'static [u8]>, first: bool) {
        self.s = s;
        self.i = 0;
        self.from = from;
        if let Some(mut parts) = self.open_text.take() {
            let mut t = Vec::new();
            let whole = self.text(&mut t);
            parts.push(t);
            self.set_text(&parts.join(&b"\\\n"[..]));
            if !whole { self.open_text = Some(parts) }
        }
        loop {
            let c = loop { match self.get() { Some(b) if b == b';' || space(b) => {} c => break c } };
            let Some(_) = c else { return };
            let mut c = c;
            let mut from = self.addr(c);
            let mut to = None;
            if let Some(a) = &from {
                if matches!(a, Addr::Plus(_) | Addr::Multiple(_)) { self.error("invalid usage of +N or ~N as first address") }
                c = self.nonblank();
                if c == Some(b',') {
                    let c2 = self.nonblank();
                    to = self.addr(c2);
                    if to.is_none() { self.error("unexpected `,'") }
                    c = self.nonblank();
                }
                let zero = match &to { None => c == Some(b'r'), Some(to) => matches!(to, Addr::Re(_)) };
                if matches!(from, Some(Addr::Line(0))) && (!zero || self.posix) { self.error("invalid usage of line address 0") }
            }
            let mut not = false;
            if c == Some(b'!') {
                not = true;
                c = self.nonblank();
                if c == Some(b'!') { self.error("multiple `!'s") }
            }
            let range = if matches!(from, Some(Addr::Line(0))) { Range::Inside } else { Range::Idle };
            let Some(c) = c else { self.error("missing command") };
            let at = self.cmds.len();
            if self.posix && to.is_some() && matches!(c, b'a' | b'i' | b'=' | b'r' | b'l') { self.error("command only uses one address") }
            let act = match c {
                b'F' | b'z' | b'W' | b'L' | b'Q' | b'R' | b'T' | b'v' | b'e' if self.posix => self.error(format!("unknown command: `{}'", c as char)),
                b'#' => {
                    if from.is_some() { self.error("comments don't accept any addresses") }
                    let start = self.i;
                    while !matches!(self.get(), None | Some(b'\n')) {}
                    // (The manual wants the end of the line right behind it, GNU's sed doesn't.)
                    if first && start == 1 && self.s[1..].starts_with(b"n") { self.silent = true }
                    continue;
                }
                b'v' => {
                    if newer(&self.word()) { self.error("expected newer version of sed") }
                    (self.strict, self.o.strict) = (false, false);
                    continue;
                }
                b'{' => { self.blocks.push((at, self.from)); Do::Block(0) }
                b'}' => {
                    let Some((b, _)) = self.blocks.pop() else { self.error("unexpected `}'") };
                    if from.is_some() { self.error("`}' doesn't want any addresses") }
                    self.end();
                    self.cmds[b].act = Do::Block(at + 1);
                    Do::Nothing
                }
                b'e' if self.sandbox => self.error("e/r/w commands disabled in sandbox mode"),
                b'e' if { let c = self.nonblank(); let none = matches!(c, None | Some(b'\n')); if !none { self.back(c) } none } => Do::Execute(Vec::new()),
                b'a' | b'i' | b'c' | b'e' => {
                    let mut t = Vec::new();
                    let mut more = false;
                    match self.nonblank() {
                        None => self.error("expected \\ after `a', `c' or `i'"),
                        Some(b'\\') if c != b'e' => {
                            let start = self.i;
                            match self.nonblank() {
                                None if self.posix => self.error("incomplete command"),
                                None => more = true,
                                Some(b'\n') => {}
                                // `a\text`: the text begins right there, with its blanks.
                                _ => self.i = start,
                            }
                        }
                        _ if self.posix => self.error("expected \\ after `a', `c' or `i'"),
                        n => self.back(n),
                    }
                    self.cmds.push(Cmd { from, to, not, act: match c { b'a' => Do::Append(Vec::new()), b'i' => Do::Insert(Vec::new()), b'c' => Do::Change(Vec::new()), _ => Do::Execute(Vec::new()) }, range, end: 0 });
                    if more { self.open_text = Some(Vec::new()); continue }
                    let whole = self.text(&mut t);
                    self.set_text(&t);
                    if !whole { self.open_text = Some(vec![t]) }
                    continue;
                }
                b':' => {
                    if from.is_some() { self.error(": doesn't want any addresses") }
                    let w = self.word();
                    if w.is_empty() { self.error("\":\" lacks a label") }
                    self.labels.insert(w, at);
                    Do::Nothing
                }
                b'b' | b't' | b'T' => {
                    let w = self.word();
                    self.jumps.push((at, w));
                    match c { b'b' => Do::Jump(0), b't' => Do::IfReplaced(0), _ => Do::IfNot(0) }
                }
                b'q' | b'Q' | b'l' | b'L' => {
                    if to.is_some() && c != b'l' { self.error("command only uses one address") }
                    let d = self.nonblank();
                    let n = if d.is_some_and(|d| d.is_ascii_digit()) && !self.posix { Some(self.number(d)) } else { self.back(d); None };
                    self.end();
                    match c { b'l' => Do::List(n.map(|n| n as usize)), _ => Do::Quit(n.unwrap_or(0) as i32, c == b'q') }
                }
                // In front of the first line.
                b'r' if to.is_none() && matches!(from, Some(Addr::Line(0))) => { from = Some(Addr::Line(1)); Do::ReadNow(self.file_name()) }
                b'r' => Do::Read(self.file_name()),
                b'R' => {
                    let name = self.file_name();
                    let i = self.ins.iter().position(|o| o.0 == name).unwrap_or_else(|| {
                        let f = input(if name == b"/dev/stdin" { b"-" } else { name.clone().leak() }).ok();
                        self.ins.push((name, f.map(|f| Reader { f, buf: Vec::new(), at: 0 })));
                        self.ins.len() - 1
                    });
                    Do::ReadLine(i)
                }
                b'w' => Do::Write(self.output()),
                b'W' => Do::WriteFirst(self.output()),
                b's' => Do::Replace(Box::new(self.replace())),
                b'y' => Do::Translate(Box::new(self.translate())),
                _ => {
                    let act = match c {
                        b'=' => Do::Number, b'd' => Do::Delete, b'D' => Do::DeleteFirst, b'F' => Do::Name, b'g' => Do::Get, b'G' => Do::GetMore, b'h' => Do::Hold, b'H' => Do::HoldMore,
                        b'x' => Do::Swap, b'n' => Do::Next, b'N' => Do::NextMore, b'p' => Do::Print, b'P' => Do::PrintFirst, b'z' => Do::Empty,
                        _ => self.error(format!("unknown command: `{}'", String::from_utf8_lossy(&[c]))),
                    };
                    self.end();
                    act
                }
            };
            self.cmds.push(Cmd { from, to, not, act, range, end: 0 });
        }
    }
    fn finish(&mut self) {
        // GNU's leaves a text as it is if the script ends with a backslash.
        if let Some(parts) = self.open_text.take() && !parts.is_empty() {
            let mut v = parts.join(&b"\\\n"[..]);
            v.push(self.eol);
            match &mut self.cmds.last_mut().unwrap().act { Do::Append(x) | Do::Insert(x) | Do::Change(x) | Do::Execute(x) => *x = v, _ => {} }
        }
        if let Some((_, from)) = self.blocks.last() { self.from = *from; self.i = 0; self.error("unmatched `{'") }
        for (at, name) in &self.jumps {
            let to = if name.is_empty() { usize::MAX } else {
                match self.labels.get(name) { Some(t) => *t, None => die(4, [b"can't find label for jump to `", &name[..], b"'"].concat()) }
            };
            match &mut self.cmds[*at].act { Do::Jump(t) | Do::IfReplaced(t) | Do::IfNot(t) => *t = to, _ => {} }
        }
    }
}

/// Whether a script wants more than sed 4.9.
fn newer(version: &[u8]) -> bool {
    let numbers = |v: &[u8]| v.split(|b| *b == b'.').map(|n| String::from_utf8_lossy(n).parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    numbers(version) > vec![4, 9]
}

/// The file that a symbolic link leads to in the end. Only the last part of the name is replaced.
fn follow_links(name: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
    let mut at = name.to_vec();
    for _ in 0..40 {
        let mut b = [0u8; 4096];
        let n = unsafe { libc::readlink(cstr(&at).as_ptr(), b.as_mut_ptr().cast(), b.len()) };
        if n < 0 {
            if errno() == libc::EINVAL { return Ok(at) }
            return Err([b"couldn't readlink ", &at[..], b": ", error_text(errno()).as_bytes()].concat());
        }
        let to = &b[..n as usize];
        if to.starts_with(b"/") { at.clear() } else { at.truncate(at.len() - base(&at).len()) }
        at.extend_from_slice(to);
    }
    Err([b"couldn't follow symlink ", name, b": ", error_text(libc::ELOOP).as_bytes()].concat())
}

/// `\t`, `\x41` and so on: the byte, and how many were read behind the backslash.
fn escape_code(s: &[u8]) -> Option<(u8, usize)> {
    let code = |most: usize, radix: u32| {
        let n = s[1..].iter().take(most).take_while(|c| (**c as char).is_digit(radix)).count();
        if n == 0 { return None }
        Some((s[1..1 + n].iter().fold(0u32, |v, c| v * radix + (*c as char).to_digit(radix).unwrap()) as u8, 1 + n))
    };
    match s.first()? {
        b'a' => Some((7, 1)), b'f' => Some((12, 1)), b'r' => Some((13, 1)), b't' => Some((9, 1)), b'v' => Some((11, 1)),
        b'c' => s.get(1).map(|c| (c.to_ascii_uppercase() ^ 0x40, 2)),
        b'd' => code(3, 10), b'o' => code(3, 8), b'x' => code(2, 16),
        _ => None,
    }
}

/// The lines of all files, one after the other.
struct Input {
    files: Vec<&'static [u8]>,
    next: usize,
    f: Option<In>,
    name: &'static [u8],
    buf: Vec<u8>,
    at: usize,
    /// Nothing more comes from this file.
    ended: bool,
    line: u64,
    eol: u8,
    separate: bool,
    slow: bool,
    tty: bool,
    follow: bool,
    /// The files are changed: `-` is one of them.
    edit: bool,
    failed: i32,
}

impl Input {
    /// Reads on in the file; false at its end.
    fn more(&mut self, out: &mut Output) -> bool {
        if self.ended { return false }
        let Some(f) = &self.f else { return false };
        if self.at > 1 << 16 { self.buf.drain(..self.at); self.at = 0 }
        if self.tty && !f.regular { out.out.flush() }
        match f.read(&mut self.buf, if self.slow && !f.regular { 1 } else { 1 << 16 }) {
            Ok(0) => self.ended = true,
            Ok(_) => {}
            Err(e) => {
                out.out.flush();
                stop(4, [b"read error on ", self.name, b": ", error_text(e).as_bytes()].concat());
            }
        }
        !self.ended
    }
    /// Opens the next file there is; false if there is none.
    fn open(&mut self, out: &mut Output, peek: bool) -> bool {
        while self.next < self.files.len() {
            let name = self.files[self.next];
            self.next += 1;
            let real = if self.follow && (self.edit || name != b"-") {
                follow_links(name).unwrap_or_else(|e| { out.out.flush(); stop(4, e) }).leak()
            } else { name };
            match input(if self.edit && name == b"-" { b"./-" } else { name }) {
                Ok(f) => {
                    // GNU's says nothing about a folder if it only looks whether there are more lines.
                    let skip = f.dir && peek;
                    self.f = Some(f);
                    self.name = real;
                    self.buf.clear();
                    self.at = 0;
                    self.ended = skip;
                    return true;
                }
                Err(e) => {
                    out.out.warn([b"can't read ", name, b": ", error_text(e).as_bytes()].concat());
                    self.failed = 2;
                }
            }
        }
        false
    }
    fn has(&mut self, out: &mut Output) -> bool {
        self.at < self.buf.len() || self.more(out)
    }
    /// Whether the line taken last was the last one.
    fn last(&mut self, out: &mut Output) -> bool {
        loop {
            if self.has(out) { return false }
            if self.separate || !self.open(out, true) { return true }
        }
    }
    /// Puts the next line of this file behind what is in `line`: whether there was one, and an end of it.
    fn take(&mut self, line: &mut Vec<u8>, out: &mut Output) -> Option<bool> {
        let mut seen = self.at;
        loop {
            if let Some(e) = memchr(self.eol, &self.buf[seen..]) {
                line.extend_from_slice(&self.buf[self.at..seen + e]);
                self.at = seen + e + 1;
                self.line += 1;
                return Some(true);
            }
            seen = self.buf.len() - self.at;
            if !self.more(out) { break }
            seen += self.at;
        }
        if self.at >= self.buf.len() { return None }
        line.extend_from_slice(&self.buf[self.at..]);
        self.at = self.buf.len();
        self.line += 1;
        Some(false)
    }
}

enum Later<'a> { Text(&'a [u8]), File(&'a [u8]), Line(Vec<u8>, bool) }

/// How a round through the script ended.
enum End { Round, Again, Quit(i32) }

struct Machine {
    /// The pattern space, and whether its line had an end.
    line: Vec<u8>,
    whole: bool,
    hold: Vec<u8>,
    /// Whether the line put aside had an end; it goes along with `x`, `g` and `h`.
    hold_whole: bool,
    aside: bool,
    replaced: bool,
    last_re: Option<usize>,
    /// Standard output, or the file that is being changed.
    main: Output,
    /// Standard output while files are being changed.
    real: Output,
    in_place: bool,
    eol: u8,
    silent: bool,
    width: usize,
    posix: bool,
    slow: bool,
}

impl Output {
    fn put(&mut self, t: &[u8]) {
        if std::mem::take(&mut self.missing) { self.out.byte(self.eol) }
        self.out.put(t);
    }
    fn line(&mut self, t: &[u8], whole: bool, eol: u8) {
        self.put(t);
        if whole { self.out.byte(eol) } else { self.missing = true }
    }
}

/// How many `-e` there were.
static EXPRESSIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn hit(a: &Addr, line: &[u8], input: &mut Input, main: &mut Output, res: &mut [Re], last_re: &mut Option<usize>) -> bool {
    let n = input.line;
    match a {
        Addr::Line(l) => *l == n,
        Addr::Step(first, step) => n >= *first && (n - first) % step == 0,
        Addr::Last => input.last(main),
        Addr::Re(re) => find(*re, line, 0, res, last_re).is_some(),
        _ => false,
    }
}

fn find(re: Pattern, line: &[u8], at: usize, res: &mut [Re], last_re: &mut Option<usize>) -> Option<(usize, usize)> {
    let i = re.or(*last_re).unwrap_or_else(|| late(format!("-e expression #{}, char 0: no previous regular expression", EXPRESSIONS.load(std::sync::atomic::Ordering::Relaxed))));
    *last_re = Some(i);
    res[i].find(line, at, line.len())
}

fn wanted(c: &mut Cmd, line: &[u8], input: &mut Input, main: &mut Output, res: &mut [Re], last_re: &mut Option<usize>) -> bool {
    let Some(from) = &c.from else { return true };
    let Some(to) = &c.to else { return hit(from, line, input, main, res, last_re) };
    let n = input.line;
    if c.range == Range::Inside {
        match to {
            Addr::Line(l) => { if n >= *l { c.range = Range::Over } return n <= *l }
            // If the end was skipped, the next line is taken for it.
            Addr::Plus(_) | Addr::Multiple(_) => { if n >= c.end { c.range = Range::Over } return true }
            to => { if hit(to, line, input, main, res, last_re) { c.range = Range::Over } return true }
        }
    }
    let start = match from {
        // A start that was skipped counts later, but only once.
        Addr::Line(l) => c.range == Range::Idle && n >= *l,
        from => hit(from, line, input, main, res, last_re),
    };
    if !start { return false }
    c.range = match to {
        Addr::Line(l) => { if *l <= n { Range::Over } else { Range::Inside } }
        Addr::Plus(k) => { c.end = n + k; if *k == 0 { Range::Over } else { Range::Inside } }
        Addr::Multiple(k) => { c.end = if *k == 0 { n } else { (n / k + 1) * k }; if c.end <= n { Range::Over } else { Range::Inside } }
        Addr::Last if input.last(main) => Range::Over,
        Addr::Step(first, step) if n >= *first && (n - first) % step == 0 => Range::Over,
        _ => Range::Inside,
    };
    if let (Addr::Line(a), Addr::Line(b)) = (from, to) && *b < n && n != *a { return false }
    true
}

impl Machine {
    fn dest<'a>(&'a mut self, d: Dest, outs: &'a mut [(Vec<u8>, Output)]) -> &'a mut Output {
        match d { Some(i) => &mut outs[i].1, None if self.in_place => &mut self.real, None => &mut self.main }
    }
    fn write(&mut self, d: Dest, outs: &mut [(Vec<u8>, Output)], t: &[u8], whole: bool) {
        let eol = self.eol;
        // `w /dev/stdout` doesn't know about ends of lines that are missing in what else goes there.
        let mut aside = self.aside;
        let o = self.dest(d, outs);
        if d.is_none() { std::mem::swap(&mut o.missing, &mut aside) }
        o.line(t, whole, eol);
        if d.is_none() { std::mem::swap(&mut o.missing, &mut aside) } else { o.out.flush() }
        self.aside = aside;
    }
    fn later(&mut self, queue: &mut Vec<Later>) {
        for l in queue.drain(..) {
            match l {
                Later::Text(t) => self.main.put(t),
                Later::Line(mut t, whole) => { if whole { t.push(self.eol) } self.main.put(&t) }
                Later::File(name) => self.file(name),
            }
        }
    }
    fn file(&mut self, name: &[u8]) {
        self.main.put(b"");
        let mut b = Vec::new();
        let name: &'static [u8] = if name == b"/dev/stdin" { b"-" } else { name.to_vec().leak() };
        if let Ok(f) = input(name) && f.read_all(&mut b).is_ok() && !b.is_empty() { self.main.put(&b) }
    }
    /// Files on their own don't share what was put aside.
    fn forget(&mut self) {
        self.hold.clear();
        self.hold_whole = true;
    }
    fn shell(&mut self, cmd: &[u8]) -> Vec<u8> {
        use std::os::unix::{ffi::OsStrExt, process::CommandExt};
        self.main.out.flush();
        self.real.out.flush();
        let cmd = &cmd[..memchr(0, cmd).unwrap_or(cmd.len())];
        std::process::Command::new("/bin/sh").arg0("sh").arg("-c").arg(std::ffi::OsStr::from_bytes(cmd)).stdin(std::process::Stdio::inherit()).stderr(std::process::Stdio::inherit())
            .output().map(|o| o.stdout).unwrap_or_default()
    }
    fn list(&mut self, width: usize) {
        let (mut v, mut col) = (Vec::new(), 0);
        for &c in &self.line {
            let mut one = Vec::with_capacity(4);
            match c {
                b'\\' => one.extend(b"\\\\"), 7 => one.extend(b"\\a"), 8 => one.extend(b"\\b"), 12 => one.extend(b"\\f"), 10 => one.extend(b"\\n"), 13 => one.extend(b"\\r"),
                9 => one.extend(b"\\t"), 11 => one.extend(b"\\v"), 0x20..=0x7e => one.push(c), _ => one.extend(format!("\\{c:03o}").as_bytes()),
            }
            if width > 0 && col + one.len() > width - 1 { v.extend([b'\\', self.eol]); col = 0 }
            col += one.len();
            v.extend(one);
        }
        v.extend([b'$', self.eol]);
        self.main.put(&v);
    }

    fn round<'a>(&mut self, cmds: &'a mut [Cmd], res: &mut [Re], input: &mut Input, outs: &mut [(Vec<u8>, Output)], ins: &mut [(Vec<u8>, Option<Reader>)], spare: &mut Vec<u8>) -> End {
        let mut queue: Vec<Later<'a>> = Vec::new();
        // The texts are only read, everything else changes: so they are taken by their address.
        let text = |t: &Vec<u8>| -> &'a [u8] { unsafe { std::slice::from_raw_parts(t.as_ptr(), t.len()) } };
        let mut at = 0;
        let mut end = End::Round;
        let mut print = !self.silent;
        while let Some(c) = cmds.get_mut(at) {
            at += 1;
            if c.from.is_some() && wanted(c, &self.line, input, &mut self.main, res, &mut self.last_re) == c.not || (c.from.is_none() && c.not) {
                if let Do::Block(to) = c.act { at = to }
                continue;
            }
            match &mut c.act {
                Do::Block(_) | Do::Nothing => {}
                Do::Number => { let mut t = Vec::new(); number(&mut t, input.line, 0); t.push(self.eol); self.main.put(&t) }
                Do::Append(t) => queue.push(Later::Text(text(t))),
                Do::Insert(t) => self.main.put(t),
                Do::Change(t) => {
                    if c.to.is_none() || c.range != Range::Inside || c.not { self.main.put(t) }
                    print = false;
                    break;
                }
                Do::Jump(to) => at = *to,
                Do::IfReplaced(to) => if std::mem::take(&mut self.replaced) { at = *to },
                Do::IfNot(to) => if !std::mem::take(&mut self.replaced) { at = *to },
                Do::Delete => { print = false; break }
                Do::DeleteFirst => {
                    print = false;
                    if let Some(e) = memchr(self.eol, &self.line) { self.line.drain(..=e); end = End::Again }
                    break;
                }
                Do::Execute(cmd) => {
                    if cmd.is_empty() {
                        let line = std::mem::take(&mut self.line);
                        self.line = self.shell(&line);
                        if self.line.last() == Some(&self.eol) { self.line.pop(); }
                        self.whole = true;
                    } else {
                        let t = self.shell(cmd);
                        self.main.put(&t);
                    }
                }
                Do::Name => { let mut t = input.name.to_vec(); t.push(self.eol); self.main.put(&t) }
                Do::Get => { self.line.clear(); self.line.extend_from_slice(&self.hold); self.whole = self.hold_whole }
                Do::GetMore => { self.line.push(self.eol); self.line.extend_from_slice(&self.hold); self.whole = self.hold_whole }
                Do::Hold => { self.hold.clear(); self.hold.extend_from_slice(&self.line); self.hold_whole = self.whole }
                Do::HoldMore => { self.hold.push(self.eol); self.hold.extend_from_slice(&self.line); self.hold_whole = self.whole }
                Do::Swap => { std::mem::swap(&mut self.line, &mut self.hold); std::mem::swap(&mut self.whole, &mut self.hold_whole) }
                Do::List(w) => { let w = w.unwrap_or(self.width); self.list(w) }
                Do::Next | Do::NextMore => {
                    let more = matches!(c.act, Do::NextMore);
                    if input.last(&mut self.main) {
                        // Without another line that's all; POSIX wants `N` to drop this one.
                        if self.posix && more { print = false }
                        end = End::Round;
                        break;
                    }
                    if more { self.line.push(self.eol) } else {
                        if !self.silent { self.main.line(&self.line, self.whole, self.eol) }
                        self.line.clear();
                    }
                    self.later(&mut queue);
                    self.replaced = false;
                    self.whole = input.take(&mut self.line, &mut self.main).unwrap_or(false);
                }
                Do::Print => self.main.line(&self.line, self.whole, self.eol),
                Do::PrintFirst => { let e = memchr(self.eol, &self.line); self.main.line(&self.line[..e.unwrap_or(self.line.len())], e.is_some() || self.whole, self.eol) }
                Do::Quit(code, p) => {
                    print &= *p;
                    if !*p { queue.clear() }
                    self.whole = true;
                    end = End::Quit(*code);
                    break;
                }
                Do::Read(name) => queue.push(Later::File(text(name))),
                Do::ReadNow(name) => self.file(name),
                Do::ReadLine(i) => if let Some(r) = &mut ins[*i].1 {
                    loop {
                        if let Some(e) = memchr(self.eol, &r.buf[r.at..]) { queue.push(Later::Line(r.buf[r.at..r.at + e].to_vec(), true)); r.at += e + 1; break }
                        if !matches!(r.f.read(&mut r.buf, 1 << 16), Ok(1..)) {
                            if r.at < r.buf.len() { queue.push(Later::Line(r.buf[r.at..].to_vec(), false)); r.at = r.buf.len() }
                            break;
                        }
                    }
                },
                Do::Write(d) => { let l = std::mem::take(&mut self.line); self.write(*d, outs, &l, self.whole); self.line = l }
                Do::WriteFirst(d) => {
                    let l = std::mem::take(&mut self.line);
                    let e = memchr(self.eol, &l);
                    self.write(*d, outs, &l[..e.unwrap_or(l.len())], e.is_some() || self.whole);
                    self.line = l;
                }
                Do::Replace(r) => {
                    if !replace(r, &self.line, res, &mut self.last_re, spare) { continue }
                    std::mem::swap(&mut self.line, spare);
                    self.replaced = true;
                    if r.run {
                        if r.print == 1 { self.main.line(&self.line, self.whole, self.eol) }
                        let line = std::mem::take(&mut self.line);
                        self.line = self.shell(&line);
                        if self.line.last() == Some(&self.eol) { self.line.pop(); }
                    }
                    if r.print > r.run as u8 { self.main.line(&self.line, self.whole, self.eol) }
                    if let Some(d) = r.file { let l = std::mem::take(&mut self.line); self.write(d, outs, &l, self.whole); self.line = l }
                }
                Do::Translate(t) => {
                    if t.chars.is_empty() && (self.line.is_ascii() || !utf8_locale()) { for b in &mut self.line { *b = t.bytes[*b as usize] } } else {
                        let l = std::mem::take(&mut self.line);
                        let mut i = 0;
                        while i < l.len() {
                            let n = char_len(&l, i);
                            match t.chars.get(&l[i..i + n]) { Some(to) => self.line.extend_from_slice(to), None if n == 1 => self.line.push(t.bytes[l[i] as usize]), None => self.line.extend_from_slice(&l[i..i + n]) }
                            i += n;
                        }
                    }
                }
                Do::Empty => self.line.clear(),
            }
        }
        if print { self.main.line(&self.line, self.whole, self.eol) }
        self.later(&mut queue);
        if self.slow { self.main.out.flush() }
        end
    }
}

/// Puts the changed line into `out`; false if nothing fits.
fn replace(r: &Replace, l: &[u8], res: &mut [Re], last_re: &mut Option<usize>, out: &mut Vec<u8>) -> bool {
    let Some(mut m) = find(r.re, l, 0, res, last_re) else { return false };
    let re = &mut res[last_re.unwrap()];
    // As GNU's, this looks at the groups of a pattern from elsewhere only when it is used for replacing the first time.
    if !re.counted {
        if r.most > re.groups && !r.posix { late(format!("-e expression #{}, char 0: invalid reference \\{} on `s' command's RHS", EXPRESSIONS.load(std::sync::atomic::Ordering::Relaxed), r.most)) }
        re.counted = true;
    }
    let mut spans = Vec::new();
    let (mut copied, mut count, mut did) = (0, 0, false);
    out.clear();
    let mut behind = usize::MAX;
    loop {
        let (s, e) = m;
        let mut at = e;
        // Nothing right behind a match isn't one of its own.
        if s == e && s == behind { at += if e < l.len() { char_len(l, e) } else { 1 }; behind = usize::MAX } else {
            count += 1;
            if count >= r.nth {
                did = true;
                out.extend_from_slice(&l[copied..s]);
                if r.most > 0 { re.captures(l, m, &mut spans) }
                put_parts(&r.with, l, m, &spans, out);
                copied = e;
                if !r.all { break }
            }
            behind = e;
            if s == e { at += if e < l.len() { char_len(l, e) } else { 1 }; }
        }
        if at > l.len() { break }
        match re.find(l, at, l.len()) { Some(n) => m = n, None => break }
    }
    if did { out.extend_from_slice(&l[copied..]) }
    did
}

fn put_parts(with: &[Part], l: &[u8], m: (usize, usize), spans: &[Option<(usize, usize)>], out: &mut Vec<u8>) {
    let (mut case, mut one) = (Case::AsIs, None);
    for p in with {
        let t: &[u8] = match p {
            Part::Text(t) => t,
            Part::Group(0) => &l[m.0..m.1],
            Part::Group(g) => match spans.get(*g) { Some(Some((a, b))) => &l[*a..*b], _ => b"" },
            Part::Case(c) => { case = *c; one = None; continue }
            Part::One(c) => { one = Some(*c); continue }
        };
        if case == Case::AsIs && one.is_none() { out.extend_from_slice(t); continue }
        let mut i = 0;
        while i < t.len() {
            let n = char_len(t, i);
            let c = one.take().unwrap_or(case);
            match std::str::from_utf8(&t[i..i + n]).ok().and_then(|s| s.chars().next()).filter(|_| c != Case::AsIs) {
                None => out.extend_from_slice(&t[i..i + n]),
                Some(ch) => {
                    let mut new = if c == Case::Upper { ch.to_uppercase().collect::<Vec<_>>() } else { ch.to_lowercase().collect() };
                    // What has no single counterpart stays.
                    if new.len() != 1 { new = vec![ch] }
                    out.extend_from_slice(new[0].encode_utf8(&mut [0; 4]).as_bytes());
                }
            }
            i += n;
        }
    }
}

/// `-n` with nothing but ranges of lines: 86% of what agents call sed for.
fn ranges(cmds: &[Cmd]) -> Option<Vec<(u64, u64)>> {
    let r: Vec<(u64, u64)> = cmds.iter().map(|c| match (&c.act, c.not, &c.from, &c.to) {
        (Do::Print, false, Some(Addr::Line(a)), None) => Some((*a, *a)),
        (Do::Print, false, Some(Addr::Line(a)), Some(Addr::Line(b))) => Some((*a, *a.max(b))),
        (Do::Print, false, Some(Addr::Line(a)), Some(Addr::Last)) => Some((*a, u64::MAX)),
        (Do::Print, false, Some(Addr::Line(a)), Some(Addr::Plus(k))) => Some((*a, a + k)),
        _ => None,
    }).collect::<Option<_>>()?;
    if !r.is_empty() && r[0].0 > 0 && r.windows(2).all(|w| w[0].1 < w[1].0) { Some(r) } else { None }
}

fn print_ranges(f: &In, r: &[(u64, u64)], out: &mut Out) -> Result<(), i32> {
    let (mut line, mut k, mut buf) = (1u64, 0, Vec::new());
    let end = r[r.len() - 1].1;
    loop {
        buf.clear();
        if f.read(&mut buf, if end > 2000 { 1 << 17 } else { 1 << 15 })? == 0 { return Ok(()) }
        let mut at = 0;
        while at < buf.len() {
            let Some(&(a, b)) = r.get(k) else {
                // A file needn't be read to its end, but who writes into a pipe must not see it closed.
                if f.regular { if f.fd == 0 { f.seek(0, libc::SEEK_END); } return Ok(()) }
                break;
            };
            // To the start of the range, or to its end.
            let (goal, print) = if line < a { (a, false) } else { (b.saturating_add(1), true) };
            let mut to = buf.len();
            if goal == u64::MAX { /* to the end of the text */ } else {
                for p in memchr_iter(b'\n', &buf[at..]) {
                    line += 1;
                    if line == goal { to = at + p + 1; break }
                }
            }
            if print { out.put(&buf[at..to]) }
            if print && line == goal { k += 1 }
            at = to;
        }
    }
}

const LONG: &[opts::Long] = &[
    ("binary", 0, 'b' as i32), ("regexp-extended", 0, 'E' as i32), ("debug", 0, L), ("in-place", 2, 'i' as i32), ("expression", 1, 'e' as i32), ("file", 1, 'f' as i32), ("line-length", 1, 'l' as i32),
    ("null-data", 0, 'z' as i32), ("zero-terminated", 0, 'z' as i32), ("quiet", 0, 'n' as i32), ("posix", 0, L + 1), ("silent", 0, 'n' as i32), ("sandbox", 0, L + 2), ("separate", 0, 's' as i32),
    ("unbuffered", 0, 'u' as i32), ("follow-symlinks", 0, L + 3),
];

pub fn sed(args: &[&'static [u8]]) -> i32 {
    let f = opts::read(args, "bsnrzuEe:f:l:i::", LONG, 1);
    let o = Opts { utf8: utf8_locale(), sed: true, ..Opts::default() };
    let mut p = Parser {
        s: Vec::new(), i: 0, from: Ok(1), o, posix: false, strict: std::env::var_os("POSIXLY_CORRECT").is_some(), sandbox: false, silent: false, spans: false, eol: b'\n', cmds: Vec::new(), res: Vec::new(), blocks: Vec::new(),
        labels: HashMap::new(), jumps: Vec::new(), open_text: None, outs: Vec::new(), ins: Vec::new(),
    };
    let columns = var("COLS").map_or(0, |v| v.trim_ascii_start().iter().take_while(|b| b.is_ascii_digit()).fold(0usize, |n, b| n.saturating_mul(10).saturating_add((b - b'0') as usize)));
    let (mut scripts, mut width, mut in_place, mut separate, mut slow, mut eol, mut follow) = (Vec::new(), if columns > 1 { columns - 1 } else { 70 }, None, false, false, b'\n', false);
    for (c, v) in f.opts {
        match c {
            L => {}
            x if x == L + 1 => (p.posix, p.strict) = (true, true),
            x if x == L + 2 => p.sandbox = true,
            x if x == L + 3 => follow = true,
            _ => match c as u8 {
                b'n' => p.silent = true, b'E' | b'r' => p.o.extended = true, b's' => separate = true, b'u' => slow = true, b'z' => eol = 0, b'b' => {}
                b'i' => { separate = true; in_place = Some(v.unwrap_or(b"")) }
                b'l' => width = parse(v.unwrap()).unwrap_or_else(|| die(1, [b"invalid line length: ", v.unwrap()].concat())) as usize,
                b'e' => scripts.push((v.unwrap(), false)),
                _ => scripts.push((v.unwrap(), true)),
            },
        }
    }
    let mut files = f.rest;
    if scripts.is_empty() {
        if files.is_empty() {
            say(crate::help::text().as_bytes());
            return 1;
        }
        scripts.push((files.remove(0), false));
    }
    let texts: Vec<(Vec<u8>, bool, &'static [u8])> = scripts.into_iter().map(|(s, file)| {
        if !file { return (s.to_vec(), false, s) }
        let mut b = Vec::new();
        if let Err(e) = input(s).and_then(|f| f.read_all(&mut b)) { die(1, [b"couldn't open file ", s, b": ", error_text(e).as_bytes()].concat()) }
        (b, true, s)
    }).collect();
    p.eol = eol;
    (p.o.posix, p.o.strict) = (p.posix, p.strict);
    // An empty pattern may use any other one for replacing.
    p.spans = texts.iter().any(|t| memchr::memmem::find(&t.0, b"s//").is_some() || t.0.windows(3).any(|w| w[0] == b's' && w[1] == w[2]));
    let mut n = 0;
    for (k, (t, file, name)) in texts.into_iter().enumerate() {
        n += !file as usize;
        p.parse(t, if file { Err(name) } else { Ok(n) }, k == 0);
    }
    p.finish();
    EXPRESSIONS.store(n, std::sync::atomic::Ordering::Relaxed);
    if files.is_empty() { if in_place.is_some() { die(4, "no input files") } files.push(b"-") }
    let mut main = Output { out: Out::new(4), missing: false, own: false, eol };
    if p.silent && files.len() == 1 && in_place.is_none() && eol == b'\n' && !slow && !follow {
        if let Some(r) = ranges(&p.cmds) && let Ok(f) = input(files[0]) && !f.dir {
            if let Err(e) = print_ranges(&f, &r, &mut main.out) { die(4, [b"read error on ", files[0], b": ", error_text(e).as_bytes()].concat()) }
            main.out.flush();
            return 0;
        }
    }
    let tty = unsafe { libc::isatty(1) == 1 };
    let mut input = Input { files, next: 0, f: None, name: b"-", buf: Vec::new(), at: 0, ended: true, line: 0, eol, separate, slow, tty, follow, edit: in_place.is_some(), failed: 0 };
    let mut m = Machine {
        line: Vec::new(), whole: true, hold: Vec::new(), hold_whole: true, aside: false, replaced: false, last_re: None, main, real: Output { out: Out::new(4), missing: false, own: false, eol },
        in_place: in_place.is_some(), eol, silent: p.silent, width, posix: p.strict, slow,
    };
    let mut spare = Vec::new();
    let mut code = 0;
    MAIN.set(&raw mut m.main.out);
    let Parser { mut cmds, mut res, mut outs, mut ins, .. } = p;
    if let Some(suffix) = in_place {
        while input.next < input.files.len() {
            let Some(edit) = Edit::start(&mut input, &mut m) else { continue };
            start_file(&mut input, &mut cmds, &mut ins);
            m.forget();
            let quit = lines(&mut m, &mut cmds, &mut res, &mut input, &mut outs, &mut ins, &mut spare);
            edit.finish(suffix, &mut m);
            if let Some(c) = quit { code = c; break }
        }
    } else if let Some(c) = lines(&mut m, &mut cmds, &mut res, &mut input, &mut outs, &mut ins, &mut spare) {
        code = c;
        // The next command goes on behind this line.
        if let Some(f) = &input.f && f.fd == 0 && f.regular { f.seek(input.at as i64 - input.buf.len() as i64, libc::SEEK_CUR); }
    }
    m.main.out.flush();
    m.real.out.flush();
    for (_, o) in &mut outs { o.out.flush(); if o.own { unsafe { libc::close(o.out.fd) }; } }
    if input.failed != 0 { input.failed } else { code }
}

/// Everything from the first line to the last; the exit code if the script ended it.
fn lines(m: &mut Machine, cmds: &mut [Cmd], res: &mut [Re], input: &mut Input, outs: &mut [(Vec<u8>, Output)], ins: &mut [(Vec<u8>, Option<Reader>)], spare: &mut Vec<u8>) -> Option<i32> {
    let mut again = false;
    loop {
        if !again {
            m.line.clear();
            m.replaced = false;
            m.whole = loop {
                if let Some(w) = input.take(&mut m.line, &mut m.main) { break w }
                if m.in_place || !input.open(&mut m.main, false) { return None }
                if input.separate { start_file(input, cmds, ins); m.forget() }
            };
        }
        match m.round(cmds, res, input, outs, ins, spare) {
            End::Round => again = false,
            End::Again => again = true,
            End::Quit(c) => return Some(c),
        }
    }
}

/// With separate files, each has its own numbers, and `R` starts over.
fn start_file(input: &mut Input, cmds: &mut [Cmd], ins: &mut [(Vec<u8>, Option<Reader>)]) {
    input.line = 0;
    for r in ins.iter_mut().filter_map(|i| i.1.as_mut()) { if r.f.seek(0, libc::SEEK_SET) >= 0 { r.buf.clear(); r.at = 0 } }
    for c in cmds { c.range = if matches!(c.from, Some(Addr::Line(0))) { Range::Inside } else { Range::Idle } }
}

/// A file that is being changed: written anew next to it, then put in its place.
struct Edit { target: Vec<u8>, temp: Vec<u8>, st: libc::stat }

impl Edit {
    fn start(input: &mut Input, m: &mut Machine) -> Option<Edit> {
        if !input.open_edit(&mut m.main) { return None }
        let target = input.name.to_vec();
        let f = input.f.as_ref().unwrap();
        if !f.regular {
            stop(4, [b"couldn't edit ", &target[..], b": not a regular file"].concat());
        }
        let st = stat_of(f.fd).unwrap_or_else(|e| die(4, error_text(e)));
        let dir = target.iter().rposition(|b| *b == b'/').map_or(&b"."[..], |i| &target[..i.max(1)]);
        let mut temp = [dir, if dir == b"/" { b"" } else { b"/" }, b"sedXXXXXX\0"].concat();
        let old = unsafe { libc::umask(0o77) };
        let fd = unsafe { libc::mkostemp(temp.as_mut_ptr().cast(), libc::O_CLOEXEC) };
        let e = errno();
        unsafe { libc::umask(old) };
        temp.pop();
        if fd < 0 { die(4, [b"couldn't open temporary file ", &temp[..], b": ", error_text(e).as_bytes()].concat()) }
        unsafe {
            if libc::fchown(fd, st.st_uid, st.st_gid) < 0 { libc::fchown(fd, u32::MAX, st.st_gid); }
            libc::fchmod(fd, st.st_mode & 0o7777);
        }
        copy_attributes(f.fd, fd);
        *TEMP.lock().unwrap() = Some(temp.clone());
        m.main = Output { out: Out::to(fd, 4), missing: false, own: true, eol: m.eol };
        Some(Edit { target, temp, st })
    }
    fn finish(self, suffix: &[u8], m: &mut Machine) {
        m.main.out.flush();
        unsafe { libc::close(m.main.out.fd) };
        let _ = self.st;
        let rename = |a: &[u8], b: &[u8]| {
            if unsafe { libc::rename(cstr(a).as_ptr(), cstr(b).as_ptr()) } < 0 { stop(4, [b"cannot rename ", a, b": ", error_text(errno()).as_bytes()].concat()) }
        };
        if !suffix.is_empty() && suffix != b"*" {
            // `*` stands for the name, with its folder.
            let to = if suffix.contains(&b'*') { suffix.split(|b| *b == b'*').collect::<Vec<_>>().join(&self.target[..]) } else { [&self.target[..], suffix].concat() };
            unsafe { libc::unlink(cstr(&to).as_ptr()) };
            if unsafe { libc::link(cstr(&self.target).as_ptr(), cstr(&to).as_ptr()) } < 0 { rename(&self.target, &to) }
        }
        rename(&self.temp, &self.target);
        TEMP.lock().unwrap().take();
        m.main = Output { out: Out::new(4), missing: false, own: false, eol: m.eol };
    }
}

/// Access lists and the like.
fn copy_attributes(from: i32, to: i32) {
    let mut names = [0u8; 2048];
    let n = unsafe { libc::flistxattr(from, names.as_mut_ptr().cast(), names.len()) };
    for name in names[..n.max(0) as usize].split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let (c, mut v) = (cstr(name), vec![0u8; 1 << 16]);
        let n = unsafe { libc::fgetxattr(from, c.as_ptr(), v.as_mut_ptr().cast(), v.len()) };
        if n >= 0 { unsafe { libc::fsetxattr(to, c.as_ptr(), v.as_ptr().cast(), n as usize, 0) }; }
    }
}

impl Input {
    /// Opens exactly the next file.
    fn open_edit(&mut self, out: &mut Output) -> bool {
        let all = std::mem::take(&mut self.files);
        self.files = all[..=self.next].to_vec();
        let ok = self.open(out, false);
        self.files = all;
        self.line = 0;
        ok
    }
}
