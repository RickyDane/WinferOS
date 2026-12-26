use crate::re::{Opts, Re, Whole};
use crate::util::*;
use memchr::{memchr, memchr_iter};

enum Addr { Line(u64), Last, Re(Box<Re>), Plus(u64) }

enum Do {
    Print,
    Delete,
    Quit,
    Number,
    Replace { re: Box<Re>, with: Vec<Part>, all: bool, nth: u64, print: bool, groups: bool },
}

enum Part { Text(Vec<u8>), Group(usize) }

struct Cmd {
    from: Option<Addr>,
    to: Option<Addr>,
    not: bool,
    act: Do,
    /// Inside a range, and the line it ends with, if known.
    inside: bool,
    end: u64,
}

struct Script<'a> { s: &'a [u8], i: usize, o: Opts }

impl Script<'_> {
    fn peek(&self) -> Option<u8> { self.s.get(self.i).copied() }
    fn spaces(&mut self) { while matches!(self.peek(), Some(b' ' | b'\t')) { self.i += 1 } }
    fn number(&mut self) -> Result<u64, Gnu> {
        let from = self.i;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) { self.i += 1 }
        parse(&self.s[from..self.i])
    }
    /// Up to the next `by` without a backslash.
    fn until(&mut self, by: u8) -> Result<Vec<u8>, Gnu> {
        let mut t = Vec::new();
        loop {
            let c = self.peek().ok_or(Gnu)?;
            self.i += 1;
            if c == by { return Ok(t) }
            if c == b'\\' {
                let n = self.peek().ok_or(Gnu)?;
                self.i += 1;
                // Another separator may mean something in the pattern itself.
                if n == by { if by != b'/' && by != b',' && by != b'#' { return Err(Gnu) } } else { t.push(c) }
                t.push(n);
            } else {
                if c == b'\n' { return Err(Gnu) }
                t.push(c);
            }
        }
    }
    fn re(&self, p: &[u8], icase: bool, spans: bool) -> Result<Box<Re>, Gnu> {
        // An empty one means the last one used.
        if p.is_empty() { return Err(Gnu) }
        Ok(Box::new(Re::new(&[p], false, Whole::No, spans, Opts { icase, ..self.o })?))
    }
    fn addr(&mut self) -> Result<Option<Addr>, Gnu> {
        Ok(Some(match self.peek() {
            Some(b'0'..=b'9') => { let n = self.number()?; if n == 0 || self.peek() == Some(b'~') { return Err(Gnu) } Addr::Line(n) }
            Some(b'$') => { self.i += 1; Addr::Last }
            Some(b'/') => {
                self.i += 1;
                let p = self.until(b'/')?;
                let icase = self.peek() == Some(b'I');
                if icase { self.i += 1 }
                if self.peek() == Some(b'M') { return Err(Gnu) }
                Addr::Re(self.re(&p, icase, false)?)
            }
            _ => return Ok(None),
        }))
    }
    fn replace(&mut self) -> Result<Do, Gnu> {
        let by = self.peek().ok_or(Gnu)?;
        if by.is_ascii_alphanumeric() || matches!(by, b'\\' | b'\n' | b' ') || by >= 0x80 { return Err(Gnu) }
        self.i += 1;
        let p = self.until(by)?;
        let (mut with, mut text, mut most) = (Vec::new(), Vec::new(), 0);
        loop {
            let c = self.peek().ok_or(Gnu)?;
            self.i += 1;
            if c == by { break }
            let group = match c {
                b'\\' => {
                    let n = self.peek().ok_or(Gnu)?;
                    self.i += 1;
                    match n {
                        b'0'..=b'9' => Some((n - b'0') as usize),
                        b'n' => { text.push(b'\n'); None }
                        b't' => { text.push(b'\t'); None }
                        n if n.is_ascii_alphanumeric() || (n == by && by == b'&') => return Err(Gnu),
                        n => { text.push(n); None }
                    }
                }
                b'&' => Some(0),
                b'\n' => return Err(Gnu),
                c => { text.push(c); None }
            };
            if let Some(g) = group {
                if !text.is_empty() { with.push(Part::Text(std::mem::take(&mut text))) }
                with.push(Part::Group(g));
                most = most.max(g);
            }
        }
        if !text.is_empty() { with.push(Part::Text(text)) }
        let (mut all, mut nth, mut print, mut icase) = (false, 0, false, false);
        loop {
            match self.peek() {
                Some(b'g') if !all => all = true,
                Some(b'p') if !print => print = true,
                Some(b'i' | b'I') => icase = true,
                Some(b'1'..=b'9') if nth == 0 => { nth = self.number()?; continue }
                None | Some(b';' | b'\n' | b' ' | b'}') => break,
                _ => return Err(Gnu),
            }
            self.i += 1;
        }
        let re = self.re(&p, icase, true)?;
        if most > re.groups || (most > 0 && re.vague_groups) { return Err(Gnu) }
        // GNU's sed takes characters apart there.
        if re.empty && self.o.utf8 && (all || nth > 1) { return Err(Gnu) }
        Ok(Do::Replace { re, with, all, nth: nth.max(1), print, groups: most > 0 })
    }
    fn all(&mut self) -> Result<Vec<Cmd>, Gnu> {
        let mut v = Vec::new();
        loop {
            while matches!(self.peek(), Some(b' ' | b'\t' | b';' | b'\n')) { self.i += 1 }
            if self.peek().is_none() { return Ok(v) }
            let from = self.addr()?;
            let mut to = None;
            self.spaces();
            if from.is_some() && self.peek() == Some(b',') {
                self.i += 1;
                self.spaces();
                to = Some(if self.peek() == Some(b'+') { self.i += 1; Addr::Plus(self.number()?) } else { self.addr()?.ok_or(Gnu)? });
                self.spaces();
            }
            let mut not = false;
            while self.peek() == Some(b'!') { not = true; self.i += 1; self.spaces() }
            let c = self.peek().ok_or(Gnu)?;
            self.i += 1;
            let act = match c {
                b'p' => Do::Print,
                b'd' => Do::Delete,
                b'=' => Do::Number,
                b'q' if to.is_none() => Do::Quit,
                b's' => self.replace()?,
                _ => return Err(Gnu),
            };
            self.spaces();
            if !matches!(self.peek(), None | Some(b';' | b'\n')) { return Err(Gnu) }
            v.push(Cmd { from, to, not, act, inside: false, end: 0 });
        }
    }
}

impl Cmd {
    fn hit(a: &mut Addr, line: &[u8], n: u64, last: bool) -> bool {
        match a {
            Addr::Line(l) => *l == n,
            Addr::Last => last,
            Addr::Re(re) => { re.new_text(); re.find(line, 0, line.len()).is_some() }
            Addr::Plus(_) => false,
        }
    }
    fn wanted(&mut self, line: &[u8], n: u64, last: bool) -> bool {
        let Some(from) = &mut self.from else { return !self.not };
        let yes = match &mut self.to {
            None => Self::hit(from, line, n, last),
            Some(to) if self.inside => match to {
                Addr::Line(_) | Addr::Plus(_) => {
                    if n >= self.end { self.inside = false }
                    // Behind the end only the start counts again.
                    n <= self.end || { let h = Self::hit(from, line, n, last); if h { self.inside = false } h }
                }
                to => { if Self::hit(to, line, n, last) { self.inside = false } true }
            },
            Some(to) => {
                let h = Self::hit(from, line, n, last);
                if h {
                    self.inside = match to {
                        Addr::Line(l) => { self.end = *l; *l > n }
                        Addr::Plus(k) => { self.end = n + *k; *k > 0 }
                        Addr::Last => !last,
                        Addr::Re(_) => true,
                    };
                }
                h
            }
        };
        yes != self.not
    }
}

struct Printer { out: Out, missing: bool }

impl Printer {
    fn line(&mut self, l: &[u8], newline: bool) {
        if std::mem::take(&mut self.missing) { self.out.byte(b'\n') }
        self.out.put(l);
        if newline { self.out.byte(b'\n') } else { self.missing = true }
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
    if !r.is_empty() && r.windows(2).all(|w| w[0].1 < w[1].0) { Some(r) } else { None }
}

fn print_ranges(f: &In, r: &[(u64, u64)], out: &mut Out) {
    let (mut line, mut k, mut buf) = (1u64, 0, Vec::new());
    let end = r[r.len() - 1].1;
    loop {
        buf.clear();
        if f.read(&mut buf, if end > 2000 { 1 << 17 } else { 1 << 15 }) == 0 { break }
        let mut at = 0;
        while at < buf.len() {
            let Some(&(a, b)) = r.get(k) else {
                // A file needn't be read to its end, but who writes into a pipe must not see it closed.
                if f.regular { return }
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

pub fn sed(args: &[&'static [u8]]) -> Res {
    let (mut silent, mut o, mut script, mut words) = (false, Opts { utf8: utf8_locale(), sed: true, ..Opts::default() }, None::<Vec<u8>>, Vec::new());
    let mut i = 0;
    while i < args.len() {
        let a = args[i];
        i += 1;
        match a {
            b"-n" | b"--quiet" | b"--silent" => silent = true,
            b"-E" | b"-r" | b"--regexp-extended" => o.extended = true,
            b"-nE" | b"-En" | b"-nr" | b"-rn" => { silent = true; o.extended = true }
            b"-e" | b"-ne" => {
                silent |= a == b"-ne";
                let s = script.get_or_insert_default();
                if !s.is_empty() { s.push(b'\n') }
                s.extend_from_slice(args.get(i).ok_or(Gnu)?);
                i += 1;
            }
            b"--" => { words.extend(&args[i..]); break }
            a if a.len() > 1 && a[0] == b'-' => return Err(Gnu),
            a => words.push(a),
        }
    }
    let script = match script { Some(s) => s, None => { if words.is_empty() { return Err(Gnu) } words.remove(0).to_vec() } };
    if script.starts_with(b"#n") { return Err(Gnu) }
    let mut cmds = Script { s: &script, i: 0, o }.all()?;
    // A numbered start that `d` skipped counts later in GNU's sed.
    let skips = cmds.iter().position(|c| matches!(c.act, Do::Delete)).unwrap_or(cmds.len());
    if cmds[skips..].iter().skip(1).any(|c| c.to.is_some() && matches!(c.from, Some(Addr::Line(_)))) { return Err(Gnu) }
    // `.` finds a newline that a replacement put there, but not here.
    if cmds.len() > 1 && cmds.iter().any(|c| matches!(&c.act, Do::Replace { with, .. } if with.iter().any(|p| matches!(p, Part::Text(t) if t.contains(&b'\n'))))) { return Err(Gnu) }
    let files = open_all(&words)?;
    let quits = cmds.iter().any(|c| matches!(c.act, Do::Quit));
    if quits && files.iter().any(|f| f.fd == 0 && f.regular) { return Err(Gnu) }
    let mut p = Printer { out: Out::new("sed", 4), missing: false };
    if silent && files.len() == 1 && (files[0].fd != 0 || !files[0].regular) {
        if let Some(r) = ranges(&cmds) {
            print_ranges(&files[0], &r, &mut p.out);
            p.out.flush();
            return Ok(0);
        }
    }
    let (mut n, mut buf, mut from, mut file, mut end) = (0u64, Vec::new(), 0, 0, false);
    let (mut made, mut spans) = (Vec::new(), Vec::new());
    // Newlines put between two files, where the first one ends without.
    let mut joints: Vec<usize> = Vec::new();
    // Reads until a whole line is there, and one byte behind it: only then it is known whether it was the last one.
    'lines: loop {
        let stop = loop {
            match memchr(b'\n', &buf[from..]) {
                Some(e) if from + e + 1 < buf.len() || end => break Some(from + e),
                None if end => break None,
                _ => {}
            }
            if from > 1 << 16 {
                buf.drain(..from);
                joints.retain_mut(|j| { *j = j.wrapping_sub(from); *j < usize::MAX / 2 });
                from = 0;
            }
            let had = buf.len();
            if files[file].read(&mut buf, 1 << 16) == 0 {
                if file + 1 == files.len() { end = true } else {
                    file += 1;
                    // The next file's first line is one of its own, even if this one ends without a newline.
                    if had > 0 && buf[had - 1] != b'\n' {
                        let mut next = Vec::new();
                        while files[file].read(&mut next, 1 << 16) == 0 { if file + 1 == files.len() { break } file += 1 }
                        if !next.is_empty() { joints.push(buf.len()); buf.push(b'\n'); buf.extend_from_slice(&next) }
                    }
                }
            }
        };
        if stop.is_none() && from == buf.len() { break }
        let (to, newline) = (stop.unwrap_or(buf.len()), stop.is_some());
        let last = end && to + newline as usize == buf.len();
        n += 1;
        let line = &buf[from..to];
        from = to + newline as usize;
        let newline = newline && !joints.contains(&to);
        let mut changed = false;
        let mut quit = false;
        let mut gone = false;
        for c in &mut cmds {
            let now: &[u8] = if changed { &made } else { line };
            if !c.wanted(now, n, last) { continue }
            match &mut c.act {
                Do::Print => p.line(now, newline),
                Do::Delete => { gone = true; break }
                Do::Quit => { quit = true; break }
                Do::Number => { let mut t = Vec::new(); number(&mut t, n, 0); p.line(&t, true) }
                Do::Replace { re, with, all, nth, print, groups } => {
                    let Some(new) = replace(re, now, with, *all, *nth, *groups, &mut spans) else { continue };
                    if *print { p.line(&new, newline) }
                    made = new;
                    changed = true;
                }
            }
        }
        if !silent && !gone { p.line(if changed { &made } else { line }, newline || quit) }
        if quit { break 'lines }
    }
    p.out.flush();
    Ok(0)
}

fn replace(re: &mut Re, l: &[u8], with: &[Part], all: bool, nth: u64, groups: bool, spans: &mut Vec<Option<(usize, usize)>>) -> Option<Vec<u8>> {
    re.new_text();
    let mut out: Option<Vec<u8>> = None;
    let (mut at, mut copied, mut count, mut behind) = (0, 0, 0, usize::MAX);
    while at <= l.len() {
        let Some((s, e)) = re.find(l, at, l.len()) else { break };
        if s == e && s == behind {
            // Nothing right behind a match isn't one of its own.
            at = s + next_char(l, s);
            behind = usize::MAX;
            continue;
        }
        count += 1;
        if count >= nth {
            let out = out.get_or_insert_with(|| Vec::with_capacity(l.len() + 32));
            out.extend_from_slice(&l[copied..s]);
            if groups && !re.captures(l, s, spans) { spans.clear() }
            for p in with {
                match p {
                    Part::Text(t) => out.extend_from_slice(t),
                    Part::Group(0) => out.extend_from_slice(&l[s..e]),
                    Part::Group(g) => if let Some(Some((a, b))) = spans.get(*g) { out.extend_from_slice(&l[*a..*b]) },
                }
            }
            copied = e;
            if !all { break }
        }
        behind = e;
        at = if e > s { e } else { e + next_char(l, e) };
    }
    let mut out = out?;
    out.extend_from_slice(&l[copied..]);
    Some(out)
}

/// Bytes of the character at `i`.
fn next_char(l: &[u8], i: usize) -> usize {
    if l.get(i).is_none_or(|b| *b < 0xc0) || !utf8_locale() { return 1 }
    (1..=4).find(|n| l.get(i..i + n).is_some_and(|c| std::str::from_utf8(c).is_ok())).unwrap_or(1)
}
