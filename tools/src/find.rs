use crate::util::*;
use crate::walk::{self, Glob, Mark, Node, Piece, Work};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

enum Test {
    Name(Glob),
    Path(Glob),
    Kind(Vec<u8>),
    Prune,
    Print,
    Not(Box<Test>),
    And(Vec<Test>),
    Or(Vec<Test>),
}

struct Seen<'a> { path: &'a [u8], name: &'a [u8], kind: u8, prune: bool, print: usize }

impl Test {
    fn holds(&self, e: &mut Seen) -> bool {
        match self {
            Test::Name(g) => g.fits(e.name),
            Test::Path(g) => g.fits(e.path),
            Test::Kind(k) => k.contains(&e.kind),
            Test::Prune => { e.prune = true; true }
            Test::Print => { e.print += 1; true }
            Test::Not(t) => !t.holds(e),
            Test::And(v) => v.iter().all(|t| t.holds(e)),
            Test::Or(v) => v.iter().any(|t| t.holds(e)),
        }
    }
}

impl Test {
    fn acts(&self) -> bool {
        match self {
            Test::Prune | Test::Print => true,
            Test::Not(t) => t.acts(),
            Test::And(v) | Test::Or(v) => v.iter().any(Test::acts),
            _ => false,
        }
    }
}

struct Parser<'a> { w: &'a [&'static [u8]], i: usize, acts: usize }

impl Parser<'_> {
    fn or(&mut self) -> Result<Test, Gnu> {
        let mut v = vec![self.and()?];
        while matches!(self.w.get(self.i), Some(&b"-o" | &b"-or")) { self.i += 1; v.push(self.and()?) }
        Ok(if v.len() == 1 { v.pop().unwrap() } else { Test::Or(v) })
    }
    fn and(&mut self) -> Result<Test, Gnu> {
        let mut v = vec![self.one()?];
        loop {
            match self.w.get(self.i) {
                None | Some(&b"-o" | &b"-or" | &b")") => break,
                Some(&b"-a" | &b"-and") => self.i += 1,
                _ => {}
            }
            // GNU looks at names first, even in front of these.
            let acted = v.iter().any(Test::acts);
            v.push(self.one()?);
            if acted && !matches!(v.last(), Some(Test::Prune | Test::Print)) { return Err(Gnu) }
        }
        Ok(if v.len() == 1 { v.pop().unwrap() } else { Test::And(v) })
    }
    fn one(&mut self) -> Result<Test, Gnu> {
        let w = *self.w.get(self.i).ok_or(Gnu)?;
        self.i += 1;
        let mut value = || { self.i += 1; self.w.get(self.i - 1).copied().ok_or(Gnu) };
        Ok(match w {
            b"!" | b"-not" => Test::Not(Box::new(self.one()?)),
            b"(" => {
                let t = self.or()?;
                if self.w.get(self.i) != Some(&&b")"[..]) { return Err(Gnu) }
                self.i += 1;
                t
            }
            b"-name" => { let v = value()?; if v.contains(&b'/') { return Err(Gnu) } Test::Name(Glob::new(v)) }
            b"-path" | b"-wholename" => { let v = value()?; if v.len() > 1 && v.ends_with(b"/") { return Err(Gnu) } Test::Path(Glob::new(v)) }
            b"-type" => Test::Kind(value()?.split(|b| *b == b',').map(|k| match k {
                b"f" => Ok(libc::DT_REG), b"d" => Ok(libc::DT_DIR), b"l" => Ok(libc::DT_LNK), _ => Err(Gnu),
            }).collect::<Result<_, _>>()?),
            b"-prune" => { Test::Prune }
            b"-print" => { self.acts += 1; Test::Print }
            _ => return Err(Gnu),
        })
    }
}

struct Job { test: Option<Test>, acts: bool, min: usize, max: usize, failed: AtomicBool }

impl Job {
    /// Prints an entry if it is wanted; true if the walk goes into it.
    fn entry(&self, path: &[u8], name: &[u8], kind: u8, depth: usize, p: &mut Piece) -> bool {
        let mut e = Seen { path, name, kind, prune: false, print: 0 };
        if depth >= self.min {
            let holds = self.test.as_ref().is_none_or(|t| t.holds(&mut e));
            for _ in 0..if self.acts { e.print } else { holds as usize } { p.text.extend_from_slice(path); p.text.push(b'\n') }
        }
        kind == libc::DT_DIR && !e.prune && depth < self.max
    }
}

impl Work for Job {
    type Local = Vec<u8>;
    fn local(&self) -> Vec<u8> { Vec::new() }
    fn run(&self, space: &mut Vec<u8>, n: &Node, p: &mut Piece) {
        match walk::entries(&n.path, space) {
            Ok(found) => for e in found {
                let path = walk::join(&n.path, &e.name);
                if self.entry(&path, &e.name, e.kind, n.depth + 1, p) { p.mark(Mark::Node(Node::new(path, n.depth + 1, Vec::new()))) }
            },
            Err(e) => {
                self.failed.store(true, Relaxed);
                let (a, b) = if utf8_locale() { ("‘", "’") } else { ("'", "'") };
                p.mark(Mark::Error([b"find: ", a.as_bytes(), &n.path, b.as_bytes(), b": ", error_text(e).as_bytes(), b"\n"].concat()));
            }
        }
    }
}

pub fn find(args: &[&'static [u8]]) -> Res {
    // For a person names are written differently.
    if unsafe { libc::isatty(1) } == 1 { return Err(Gnu) }
    let n = args.iter().position(|a| a.starts_with(b"-") || matches!(*a, b"(" | b"!" | b")" | b",")).unwrap_or(args.len());
    let (starts, mut rest) = args.split_at(n);
    let (mut min, mut max) = (0, usize::MAX);
    while let [what @ (b"-maxdepth" | b"-mindepth"), v, more @ ..] = rest {
        let v = parse(v)? as usize;
        if *what == b"-maxdepth" { max = v } else { min = v }
        rest = more;
    }
    let mut p = Parser { w: rest, i: 0, acts: 0 };
    let test = if rest.is_empty() { None } else { Some(p.or()?) };
    if p.i != rest.len() { return Err(Gnu) }
    walk::set_locale();
    let job = Job { test, acts: p.acts > 0, min, max, failed: AtomicBool::new(false) };
    let mut nodes = Vec::new();
    let mut first = Vec::new();
    let here = [&b"."[..]];
    for s in if starts.is_empty() { &here[..] } else { starts } {
        let kind = walk::kind_of(s).map_err(|_| Gnu)?;
        let bare = &s[..s.iter().rposition(|b| *b != b'/').map_or(1, |i| i + 1).min(s.len())];
        let name = if bare == b"/" { bare } else { &bare[memchr::memrchr(b'/', bare).map_or(0, |i| i + 1)..] };
        // A link with a slash behind it is the folder it leads to.
        if kind == libc::DT_LNK && s.ends_with(b"/") { return Err(Gnu) }
        let mut piece = Piece::default();
        let into = job.entry(s, name, kind, 0, &mut piece);
        first.push((piece.text, if into { Some(Node::new(s.to_vec(), 0, Vec::new())) } else { None }));
    }
    let mut out = Out::new("find", 1);
    for (text, node) in first {
        out.put(&text);
        nodes.extend(node);
        walk::run(&job, std::mem::take(&mut nodes), &mut out);
    }
    out.flush();
    Ok(job.failed.load(Relaxed) as i32)
}
