use crate::ls::{Names, mode};
use crate::re::{Opts, Re, Whole};
use crate::util::*;
use crate::walk::{self, Glob, Mark, Node, Piece, Work};
use std::cell::{Cell, OnceCell};
use std::cmp::Ordering;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// `+N`, `-N` or `N`.
#[derive(Clone, Copy)]
struct Num(Ordering, u64);

impl Num {
    fn fits(self, n: u64) -> bool { n.cmp(&self.1) == self.0 }
}

type Stamp = (i64, i64);

enum Test {
    Name(Glob),
    Path(Glob),
    Link(Glob),
    Regex(Mutex<Re>),
    Kind(Vec<u8>, bool),
    True,
    False,
    Prune,
    Quit,
    Empty,
    /// access(2)
    May(i32),
    Size(Num, u64),
    Links(Num),
    Inode(Num),
    User(Num),
    Group(Num),
    NoUser,
    NoGroup,
    /// How old: which time, from when on, and the length of the window if it is one.
    Age(u8, Ordering, f64, f64),
    Newer(u8, Stamp),
    Used(Ordering, f64),
    Same((u64, u64)),
    /// b'-' all of the bits, b'/' any, 0 exactly; for others and for folders.
    Perm(u8, u32, u32),
    System(Vec<u8>),
    Print(Dest, u8),
    Printf(Dest, Vec<Field>),
    List(Dest, Mutex<[usize; 6]>),
    Exec(Box<Exec>),
    Delete,
    Not(Box<Test>),
    And(Vec<Test>),
    Or(Vec<Test>),
    Comma(Vec<Test>),
}

type Dest = Option<usize>;

struct Exec { words: Vec<&'static [u8]>, many: bool, dir: bool, ask: bool, waiting: Mutex<Waiting> }

/// The names a command still has to get, their length, the folder it runs in, and whether they were given as a start (these get a run of their own with -execdir).
type Waiting = (Vec<Vec<u8>>, usize, Vec<u8>, bool);

enum Field { Text(Vec<u8>), Value { left: bool, zero: bool, alt: bool, sign: u8, width: usize, precision: Option<usize>, what: u8, sub: u8 }, Stop }

struct Entry<'a> { path: &'a [u8], name: &'a [u8], start: usize, kind: u8, depth: usize, st: OnceCell<Option<libc::stat>>, prune: Cell<bool>, quit: Cell<bool>, out: &'a mut Piece }

struct Job {
    test: Test,
    /// There is an `-execdir ... +`: what waits for it is run whenever the depth changes. The depth of the last entry.
    by_folder: bool,
    level: std::sync::atomic::AtomicUsize,
    min: usize,
    max: usize,
    /// Links: b'P' none, b'H' only given ones, b'L' all.
    follow: u8,
    one_system: bool,
    depth: bool,
    tty: bool,
    files: Vec<(Vec<u8>, Mutex<Out>)>,
    names: Mutex<Names>,
    now: Stamp,
    failed: AtomicBool,
    out: Mutex<Out>,
}

fn secs(t: Stamp) -> f64 { t.0 as f64 + t.1 as f64 / 1e9 }

fn stamp(st: &libc::stat, which: u8) -> Stamp {
    match which { b'a' => (st.st_atime as i64, st.st_atime_nsec as i64), b'c' => (st.st_ctime as i64, st.st_ctime_nsec as i64), _ => (st.st_mtime as i64, st.st_mtime_nsec as i64) }
}

fn born(path: &[u8]) -> Option<Stamp> {
    let mut x = unsafe { std::mem::zeroed::<libc::statx>() };
    let ok = unsafe { libc::statx(libc::AT_FDCWD, cstr(path).as_ptr(), libc::AT_SYMLINK_NOFOLLOW, libc::STATX_BTIME, &mut x) } == 0 && x.stx_mask & libc::STATX_BTIME != 0;
    ok.then_some((x.stx_btime.tv_sec, x.stx_btime.tv_nsec as i64))
}

fn letter(kind: u8) -> u8 {
    match kind { libc::DT_REG => b'f', libc::DT_DIR => b'd', libc::DT_LNK => b'l', libc::DT_FIFO => b'p', libc::DT_SOCK => b's', libc::DT_BLK => b'b', libc::DT_CHR => b'c', _ => b'U' }
}

impl Job {
    fn complain(&self, path: &[u8], e: i32, p: &mut Piece) {
        self.failed.store(true, Relaxed);
        p.mark(Mark::Error([prog(), b": ", &quote(path)[..], b": ", error_text(e).as_bytes(), b"\n"].concat()));
    }
    fn look(&self, path: &[u8], depth: usize) -> Result<libc::stat, i32> {
        if self.follow == b'L' || (self.follow == b'H' && depth == 0) {
            // A link to nowhere counts as itself.
            match walk::stat(path) { Err(libc::ENOENT | libc::ELOOP) => walk::lstat(path), r => r }
        } else { walk::lstat(path) }
    }
    fn with_stat(&self, e: &mut Entry, f: impl FnOnce(&libc::stat) -> bool) -> bool {
        if e.st.get().is_none() {
            let st = match self.look(e.path, e.depth) { Ok(s) => Some(s), Err(n) => { self.complain(e.path, n, e.out); None } };
            let _ = e.st.set(st);
        }
        e.st.get().unwrap().as_ref().is_some_and(f)
    }
    /// Text goes to its place in the output, or to a file.
    fn put(&self, d: Dest, t: &[u8], e: &mut Entry) {
        match d { None => e.out.text.extend_from_slice(t), Some(i) => self.files[i].1.lock().unwrap().put(t) }
    }
    /// Everything printed so far has to be out before others write.
    fn flush(&self, e: &mut Entry) {
        let mut out = self.out.lock().unwrap();
        print(e.out, &mut out);
        out.flush();
        for f in &self.files { f.1.lock().unwrap().flush() }
    }

    fn holds(&self, t: &Test, e: &mut Entry) -> bool {
        match t {
            Test::Name(g) => g.fits(e.name),
            Test::Path(g) => g.fits(e.path),
            Test::Link(g) => e.kind == libc::DT_LNK && g.fits(&link(e.path)),
            Test::Regex(re) => { let mut re = re.lock().unwrap(); re.new_text(); re.find(e.path, 0, e.path.len()).is_some() }
            Test::Kind(k, false) => k.contains(&e.kind),
            Test::Kind(k, true) => {
                // The other way round than `-type` as far as links are concerned.
                let kind = if self.follow == b'L' || (self.follow == b'H' && e.depth == 0) { walk::lstat(e.path) } else { walk::stat(e.path).or_else(|_| walk::lstat(e.path)) };
                kind.is_ok_and(|s| k.contains(&walk::kind(&s)))
            }
            Test::True => true,
            Test::False => false,
            Test::Prune => { if !self.depth { e.prune.set(true) } true }
            Test::Quit => { e.quit.set(true); true }
            Test::Empty => match e.kind {
                libc::DT_DIR => match walk::entries(e.path, &mut Vec::new()) { Ok(v) => v.is_empty(), Err(n) => { self.complain(e.path, n, e.out); false } },
                libc::DT_REG => self.with_stat(e, |s| s.st_size == 0),
                _ => false,
            },
            Test::May(m) => unsafe { libc::access(cstr(e.path).as_ptr(), *m) == 0 },
            Test::Size(n, unit) => self.with_stat(e, |s| n.fits((s.st_size as u64).div_ceil(*unit))),
            Test::Links(n) => self.with_stat(e, |s| n.fits(s.st_nlink as u64)),
            Test::Inode(n) => self.with_stat(e, |s| n.fits(s.st_ino as u64)),
            Test::User(n) => self.with_stat(e, |s| n.fits(s.st_uid as u64)),
            Test::Group(n) => self.with_stat(e, |s| n.fits(s.st_gid as u64)),
            Test::NoUser => { let mut id = None; self.with_stat(e, |s| { id = Some(s.st_uid); true }); id.is_some_and(|i| self.names.lock().unwrap().user(i).is_none()) }
            Test::NoGroup => { let mut id = None; self.with_stat(e, |s| { id = Some(s.st_gid); true }); id.is_some_and(|i| self.names.lock().unwrap().group(i).is_none()) }
            Test::Age(which, how, from, window) => self.with_stat(e, |s| {
                let d = secs(stamp(s, *which)) - from;
                match how { Ordering::Equal => d > 0.0 && d <= *window, Ordering::Greater => d < 0.0, Ordering::Less => d > 0.0 }
            }),
            Test::Newer(b'B', t) => born(e.path).is_some_and(|b| b > *t),
            Test::Newer(which, t) => self.with_stat(e, |s| stamp(s, *which) > *t),
            Test::Used(how, days) => self.with_stat(e, |s| {
                let d = secs(stamp(s, b'a')) - secs(stamp(s, b'c')) - days * 86400.0;
                match how { Ordering::Equal => d > 0.0 && d <= 86400.0, Ordering::Greater => d > 0.0, Ordering::Less => d < 0.0 }
            }),
            Test::Same(id) => self.with_stat(e, |s| walk::id(s) == *id),
            Test::Perm(how, other, folder) => self.with_stat(e, |s| {
                let (m, want) = (s.st_mode as u32 & 0o7777, if is(s, libc::S_IFDIR) { *folder } else { *other });
                match how { b'-' => m & want == want, b'/' => want == 0 || m & want != 0, _ => m == want }
            }),
            Test::System(name) => { let mut dev = None; self.with_stat(e, |s| { dev = Some(s.st_dev as u64); true }); dev.is_some_and(|d| system(d) == *name) }
            Test::Print(d, end) => {
                if self.tty && d.is_none() && *end != 0 { let t = shown(e.path); self.put(*d, &t, e) } else { let p = e.path; self.put(*d, p, e) }
                self.put(*d, &[*end], e);
                true
            }
            Test::Printf(d, f) => { let t = self.printf(f, e); self.put(*d, &t, e); true }
            Test::List(d, widths) => {
                let mut t = Vec::new();
                self.with_stat(e, |_| true);
                if let Some(Some(s)) = e.st.get() { self.long(s, e, &mut widths.lock().unwrap(), &mut t) }
                self.put(*d, &t, e);
                true
            }
            Test::Exec(x) => self.exec(x, e),
            Test::Delete => {
                if e.path == b"." { return true }
                let folder = e.kind == libc::DT_DIR;
                // What comes behind may still ask for a folder's data.
                if folder { self.with_stat(e, |_| true); }
                if unsafe { libc::unlinkat(libc::AT_FDCWD, cstr(e.path).as_ptr(), if folder { libc::AT_REMOVEDIR } else { 0 }) } == 0 { return true }
                let n = errno();
                self.failed.store(true, Relaxed);
                e.out.mark(Mark::Error([prog(), b": cannot delete ", &quote(e.path)[..], b": ", error_text(n).as_bytes(), b"\n"].concat()));
                false
            }
            Test::Not(t) => !self.holds(t, e),
            Test::And(v) => v.iter().all(|t| self.holds(t, e) && !e.quit.get()),
            Test::Or(v) => v.iter().any(|t| self.holds(t, e) || e.quit.get()),
            Test::Comma(v) => { let mut r = false; for t in v { r = self.holds(t, e); if e.quit.get() { break } } r }
        }
    }

    fn exec(&self, x: &Exec, e: &mut Entry) -> bool {
        let slash = memchr::memrchr(b'/', e.path.strip_suffix(b"/").unwrap_or(e.path));
        let dir = match slash { Some(0) => &b"/"[..], Some(i) => &e.path[..i], None => b"." };
        let slashed: &[u8] = if e.path.ends_with(b"/") && !e.name.ends_with(b"/") { b"/" } else { b"" };
        let arg = if x.dir { if e.path == b"/" { b"/".to_vec() } else { [b"./", e.name, slashed].concat() } } else { e.path.to_vec() };
        if x.many {
            let mut w = x.waiting.lock().unwrap();
            let fixed: usize = x.words.iter().map(|w| w.len() + 1).sum();
            if !w.0.is_empty() && (w.1 + arg.len() + 1 + fixed > 128 << 10 || (x.dir && (w.2 != dir || w.3 || e.depth == 0))) { self.flush(e); self.batch(x, &mut w) }
            w.1 += arg.len() + 1;
            w.0.push(arg);
            w.3 = e.depth == 0;
            if w.2 != dir { w.2 = dir.to_vec() }
            return true;
        }
        self.flush(e);
        let words: Vec<Vec<u8>> = x.words.iter().map(|w| replace(w, &arg)).collect();
        if x.ask {
            say(&[b"< ", &words[0][..], b" ... ", e.path, b" > ? "].concat());
            let (mut line, mut b) = (Vec::new(), [0u8]);
            while unsafe { libc::read(0, b.as_mut_ptr().cast(), 1) } == 1 && b[0] != b'\n' { line.push(b[0]) }
            if !matches!(line.first(), Some(b'y' | b'Y')) { return false }
        }
        self.start(x, &words, if x.dir { Some(dir) } else { None }) == Some(0)
    }
    /// Runs a command; its exit code.
    fn start(&self, x: &Exec, words: &[Vec<u8>], dir: Option<&[u8]>) -> Option<i32> {
        let os = |b: &[u8]| std::ffi::OsString::from_vec(b.to_vec());
        let mut c = std::process::Command::new(os(&words[0]));
        c.args(words[1..].iter().map(|w| os(w)));
        if let Some(d) = dir { c.current_dir(os(d)); }
        if x.ask { c.stdin(std::process::Stdio::null()); }
        match c.status() {
            Ok(s) => { use std::os::unix::process::ExitStatusExt; s.code().or(s.signal().map(|n| 128 + n)) }
            Err(e) => { warn([&quote(&words[0])[..], b": ", error_text(e.raw_os_error().unwrap_or(0)).as_bytes()].concat()); None }
        }
    }
    fn batch(&self, x: &Exec, w: &mut Waiting) {
        let mut words: Vec<Vec<u8>> = x.words.iter().map(|w| w.to_vec()).collect();
        words.append(&mut w.0);
        w.1 = 0;
        if self.start(x, &words, if x.dir { Some(&w.2) } else { None }) != Some(0) { self.failed.store(true, Relaxed) }
    }
    /// The commands that still have names waiting.
    fn rest(&self, t: &Test, folders: bool) {
        match t {
            Test::Exec(x) if x.many && (x.dir || !folders) => { let mut w = x.waiting.lock().unwrap(); if !w.0.is_empty() { self.batch(x, &mut w) } }
            Test::Not(t) => self.rest(t, folders),
            Test::And(v) | Test::Or(v) | Test::Comma(v) => for t in v { self.rest(t, folders) },
            _ => {}
        }
    }

    fn long(&self, s: &libc::stat, e: &Entry, w: &mut [usize; 6], t: &mut Vec<u8>) {
        let mut names = self.names.lock().unwrap();
        let mut put = |t: &mut Vec<u8>, i: usize, v: Vec<u8>, left: bool| {
            w[i] = w[i].max(v.len());
            let pad = w[i] - v.len();
            if !left { t.resize(t.len() + pad, b' ') }
            t.extend_from_slice(&v);
            if left { t.resize(t.len() + pad, b' ') }
            t.push(b' ');
        };
        put(t, 0, s.st_ino.to_string().into_bytes(), false);
        put(t, 1, (s.st_blocks as u64).div_ceil(2).to_string().into_bytes(), false);
        t.extend_from_slice(&mode(s.st_mode));
        t.push(b' ');
        put(t, 2, s.st_nlink.to_string().into_bytes(), false);
        put(t, 3, names.user(s.st_uid).unwrap_or_else(|| s.st_uid.to_string().into_bytes()), true);
        put(t, 4, names.group(s.st_gid).unwrap_or_else(|| s.st_gid.to_string().into_bytes()), true);
        if is(s, libc::S_IFCHR) || is(s, libc::S_IFBLK) {
            t.extend_from_slice(format!("{:>3}, {:>3} ", libc::major(s.st_rdev as _), libc::minor(s.st_rdev as _)).as_bytes());
        } else { put(t, 5, s.st_size.to_string().into_bytes(), false) }
        let m = s.st_mtime as i64;
        let recent = m > self.now.0 - 31556952 / 2 && m <= self.now.0 + 3600;
        t.extend(strftime(if recent { c"%b %e %H:%M" } else { c"%b %e  %Y" }, &local_time(m)));
        t.push(b' ');
        t.extend(escaped(e.path));
        if is(s, libc::S_IFLNK) { t.extend_from_slice(b" -> "); t.extend(escaped(&link(e.path))) }
        t.push(b'\n');
    }

    fn printf(&self, fields: &[Field], e: &mut Entry) -> Vec<u8> {
        let mut out = Vec::new();
        for f in fields {
            let (left, zero, alt, sign, width, precision, what, sub) = match f {
                Field::Text(t) => { out.extend_from_slice(t); continue }
                Field::Stop => { self.flush(e); break }
                Field::Value { left, zero, alt, sign, width, precision, what, sub } => (*left, *zero, *alt, *sign, *width, *precision, *what, *sub),
            };
            let mut numeric = false;
            let start = e.start;
            let mut v: Vec<u8> = match what {
                b'p' => e.path.to_vec(),
                // One slash at the end stays.
                b'f' => { let p = trimmed(e.path); let end = p.len() + (e.path.len() > p.len()) as usize; e.path[memchr::memrchr(b'/', p).filter(|_| p != b"/").map_or(0, |i| i + 1)..end].to_vec() }
                b'h' => { let p = trimmed(e.path); match memchr::memrchr(b'/', p) { Some(i) => p[..i].to_vec(), None => b".".to_vec() } }
                b'H' => e.path[..start].to_vec(),
                b'P' => { let r = &e.path[start..]; r.strip_prefix(b"/").unwrap_or(r).to_vec() }
                b'd' => { numeric = true; e.depth.to_string().into_bytes() }
                b'y' => vec![letter(e.kind)],
                b'Y' => if e.kind == libc::DT_LNK { match walk::stat(e.path) { Ok(s) => vec![letter(walk::kind(&s))], Err(libc::ENOENT | libc::ENOTDIR) => b"N".to_vec(), Err(libc::ELOOP) => b"L".to_vec(), _ => b"?".to_vec() } } else { vec![letter(e.kind)] },
                b'l' => if e.kind == libc::DT_LNK { link(e.path) } else { Vec::new() },
                b'Z' => Vec::new(),
                b'B' => born(e.path).map(|t| time(t, sub)).unwrap_or_default(),
                _ => {
                    self.with_stat(e, |_| true);
                    let Some(Some(s)) = e.st.get() else { continue };
                    match what {
                        b's' => s.st_size.to_string().into_bytes(),
                        b'b' => s.st_blocks.to_string().into_bytes(),
                        b'k' => (s.st_blocks as u64).div_ceil(2).to_string().into_bytes(),
                        b'i' => s.st_ino.to_string().into_bytes(),
                        b'n' => s.st_nlink.to_string().into_bytes(),
                        b'D' => s.st_dev.to_string().into_bytes(),
                        b'U' => s.st_uid.to_string().into_bytes(),
                        b'G' => s.st_gid.to_string().into_bytes(),
                        b'u' => self.names.lock().unwrap().user(s.st_uid).unwrap_or_else(|| s.st_uid.to_string().into_bytes()),
                        b'g' => self.names.lock().unwrap().group(s.st_gid).unwrap_or_else(|| s.st_gid.to_string().into_bytes()),
                        b'm' => { numeric = true; format!("{}{:o}", if alt && s.st_mode & 0o7777 != 0 { "0" } else { "" }, s.st_mode & 0o7777).into_bytes() }
                        b'M' => mode(s.st_mode).to_vec(),
                        b'F' => system(s.st_dev as u64),
                        b'S' => {
                            let v = if s.st_size == 0 { if s.st_blocks == 0 { 1.0 } else { 0.0 } } else { 512.0 * s.st_blocks as f64 / s.st_size as f64 };
                            let mut b = [0u8; 64];
                            let n = unsafe { libc::snprintf(b.as_mut_ptr().cast(), b.len(), c"%g".as_ptr(), v) };
                            b[..n as usize].to_vec()
                        }
                        b'a' => time(stamp(s, b'a'), if sub == 0 { b'\0' } else { sub }), b'c' => time(stamp(s, b'c'), sub), b't' => time(stamp(s, b'm'), sub),
                        b'A' => time(stamp(s, b'a'), sub), b'C' => time(stamp(s, b'c'), sub), b'T' => time(stamp(s, b'm'), sub),
                        _ => Vec::new(),
                    }
                }
            };
            if let Some(p) = precision { if numeric { while v.len() < p { v.insert(0, b'0') } } else { v.truncate(p) } }
            if numeric && sign != 0 && what == b'd' { v.insert(0, sign) }
            // On a screen names mustn't control it.
            if self.tty && matches!(what, b'p' | b'f' | b'h' | b'H' | b'P' | b'l') { v = shown(&v) }
            let pad = width.saturating_sub(v.len());
            if !left { out.resize(out.len() + pad, if zero && numeric && precision.is_none() { b'0' } else { b' ' }) }
            out.extend_from_slice(&v);
            if left { out.resize(out.len() + pad, b' ') }
        }
        out
    }

    /// Looks at one entry; true if the walk goes into it.
    fn entry(&self, path: &[u8], name: &[u8], start: usize, kind: u8, st: Option<libc::stat>, depth: usize, p: &mut Piece) -> (bool, bool) {
        let mut e = Entry { path, name, start, kind, depth, st: OnceCell::new(), prune: Cell::new(false), quit: Cell::new(false), out: p };
        if let Some(s) = st { let _ = e.st.set(Some(s)); }
        if depth >= self.min && depth <= self.max { self.holds(&self.test, &mut e); }
        (kind == libc::DT_DIR && !e.prune.get() && depth < self.max, e.quit.get())
    }

    /// What's in a folder, with links followed if wanted.
    fn inside(&self, path: &[u8], space: &mut Vec<u8>) -> Result<Vec<walk::Entry>, i32> {
        let mut v = walk::entries(path, space)?;
        if self.follow == b'L' { for e in v.iter_mut().filter(|e| e.kind == libc::DT_LNK) { if let Ok(s) = walk::stat(&walk::join(path, &e.name)) { e.kind = walk::kind(&s) } } }
        Ok(v)
    }
    /// Whether the walk may go on in this folder; its number then is the last one of `above`.
    fn enter(&self, path: &[u8], above: &mut Vec<(u64, u64)>) -> bool {
        if self.follow != b'L' && !self.one_system { return true }
        let Ok(s) = walk::stat(path) else { return true };
        let id = walk::id(&s);
        if self.one_system && above.first().is_some_and(|a| a.0 != id.0) { return false }
        above.push(id);
        true
    }
    /// A link back to a folder this one is in: reported, and left out.
    fn looped(&self, path: &[u8], start: usize, kind: u8, above: &[(u64, u64)], p: &mut Piece) -> bool {
        if self.follow != b'L' || kind != libc::DT_DIR || above.is_empty() { return false }
        let Some(at) = walk::stat(path).ok().and_then(|s| above.iter().position(|a| *a == walk::id(&s))) else { return false };
        self.failed.store(true, Relaxed);
        let mut top = path;
        if at == 0 { top = &path[..start] } else { for _ in at..above.len() { top = &top[..memchr::memrchr(b'/', top).unwrap_or(top.len())] } }
        p.mark(Mark::Error([prog(), b": File system loop detected; ", &quote(path)[..], b" is part of the same file system loop as ", &quote(top), b".\n"].concat()));
        true
    }

    /// One after the other, for everything that has effects. False when it's to end.
    fn walk(&self, path: &[u8], name: &[u8], start: usize, kind: u8, st: Option<libc::stat>, depth: usize, above: &mut Vec<(u64, u64)>, space: &mut Vec<u8>) -> bool {
        let mut p = Piece::default();
        if self.looped(path, start, kind, above, &mut p) { self.show(&mut p); return true }
        let mut into = kind == libc::DT_DIR && depth < self.max;
        self.at_level(depth);
        // A folder that comes after what is in it is described as it was before.
        let st = if self.depth && kind == libc::DT_DIR && st.is_none() { self.look(path, depth).ok() } else { st };
        if !self.depth {
            let (i, quit) = self.entry(path, name, start, kind, st, depth, &mut p);
            into = i;
            self.show(&mut p);
            if quit { return false }
        }
        if into {
            let had = above.len();
            if self.enter(path, above) {
                match self.inside(path, space) {
                    Ok(v) => for e in v { if !self.walk(&walk::join(path, &e.name), &e.name, start, e.kind, None, depth + 1, above, space) { return false } },
                    Err(e) => self.complain(path, e, &mut p),
                }
            }
            above.truncate(had);
            self.at_level(depth);
        }
        if self.depth {
            self.show(&mut p);
            let (_, quit) = self.entry(path, name, start, kind, st, depth, &mut p);
            self.show(&mut p);
            if quit { return false }
        }
        self.show(&mut p);
        true
    }
    fn at_level(&self, depth: usize) {
        if self.by_folder && self.level.swap(depth, Relaxed) != depth {
            self.out.lock().unwrap().flush();
            self.rest(&self.test, true);
        }
    }
    fn show(&self, p: &mut Piece) {
        if !p.text.is_empty() || !p.marks.is_empty() { print(p, &mut self.out.lock().unwrap()) }
    }
}

fn by_folder(t: &Test) -> bool {
    match t {
        Test::Exec(x) => x.many && x.dir,
        Test::Not(t) => by_folder(t),
        Test::And(v) | Test::Or(v) | Test::Comma(v) => v.iter().any(by_folder),
        _ => false,
    }
}

fn print(p: &mut Piece, out: &mut Out) {
    let mut at = 0;
    for (to, m) in p.marks.drain(..) {
        out.put(&p.text[at..to]);
        at = to;
        if let Mark::Error(e) = m { out.flush(); say(&e) }
    }
    out.put(&p.text[at..]);
    p.text.clear();
}

/// Without slashes at the end.
fn trimmed(p: &[u8]) -> &[u8] {
    &p[..p.iter().rposition(|b| *b != b'/').map_or(1, |i| i + 1).min(p.len())]
}

fn link(path: &[u8]) -> Vec<u8> {
    std::fs::read_link(std::ffi::OsStr::from_bytes(path)).map(|l| l.into_os_string().into_vec()).unwrap_or_default()
}

fn replace(w: &[u8], by: &[u8]) -> Vec<u8> {
    let (mut v, mut at) = (Vec::new(), 0);
    for i in memchr::memmem::find_iter(w, b"{}") { v.extend_from_slice(&w[at..i]); v.extend_from_slice(by); at = i + 2 }
    v.extend_from_slice(&w[at..]);
    v
}

/// For a screen: `?` for what isn't a character.
fn shown(b: &[u8]) -> Vec<u8> {
    let (mut v, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let n = char_len(b, i);
        if n > 1 { v.extend_from_slice(&b[i..i + n]) } else { v.push(if (0x20..0x7f).contains(&b[i]) { b[i] } else { b'?' }) }
        i += n;
    }
    v
}

fn escaped(b: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    for &c in b {
        match c {
            b'\\' => v.extend(b"\\\\"), b'\n' => v.extend(b"\\n"), 8 => v.extend(b"\\b"), b'\r' => v.extend(b"\\r"), b'\t' => v.extend(b"\\t"), 12 => v.extend(b"\\f"), b' ' => v.extend(b"\\ "), b'"' => v.extend(b"\\\""),
            0x21..=0x7e => v.push(c), _ => v.extend(format!("\\{c:03o}").as_bytes()),
        }
    }
    v
}

/// The kind of file system a device has.
fn system(dev: u64) -> Vec<u8> {
    let id = format!("{}:{}", libc::major(dev as _), libc::minor(dev as _));
    std::fs::read_to_string("/proc/self/mountinfo").ok().and_then(|t| {
        t.lines().filter(|l| l.split(' ').nth(2) == Some(&id)).last().and_then(|l| l.split(" - ").nth(1)?.split(' ').next().map(|s| s.as_bytes().to_vec()))
    }).unwrap_or_else(|| b"unknown".to_vec())
}

/// `%T` and its relatives; without a letter as ctime writes it.
fn time(t: Stamp, what: u8) -> Vec<u8> {
    let part = format!("{:09}0", t.1);
    let tm = local_time(t.0);
    let f = |s: &std::ffi::CStr| strftime(s, &tm);
    match what {
        0 => [&f(c"%a %b %e %H:%M:%S.")[..], part.as_bytes(), &f(c" %Y")].concat(),
        b'@' => format!("{}.{part}", t.0).into_bytes(),
        b'+' => [&f(c"%Y-%m-%d+%H:%M:%S.")[..], part.as_bytes()].concat(),
        b'S' => [&f(c"%S.")[..], part.as_bytes()].concat(),
        b'T' | b'X' => [&f(c"%H:%M:%S.")[..], part.as_bytes()].concat(),
        b'r' => f(c"%I:%M:%S %p"),
        b'c' => f(c"%a %b %e %H:%M:%S %Y"),
        c => f(&cstr(&[b'%', c])),
    }
}

impl Work for Job {
    type Local = Vec<u8>;
    fn local(&self) -> Vec<u8> { Vec::new() }
    fn run(&self, space: &mut Vec<u8>, n: &Node, p: &mut Piece) {
        let mut above = n.above.clone();
        if !self.enter(&n.path, &mut above) { return }
        let start = n.files[0].len();
        match self.inside(&n.path, space) {
            Ok(found) => for e in found {
                let path = walk::join(&n.path, &e.name);
                if self.looped(&path, start, e.kind, &above, p) { continue }
                if self.entry(&path, &e.name, start, e.kind, None, n.depth + 1, p).0 { p.mark(Mark::Node(Node::below(path, n.depth + 1, n.files.clone(), above.clone()))) }
            },
            Err(e) => self.complain(&n.path, e, p),
        }
    }
}

struct Parser { w: Vec<&'static [u8]>, i: usize, acts: bool, serial: bool, regex: &'static [u8], day: bool, files: Vec<(Vec<u8>, Mutex<Out>)>, min: usize, max: usize, follow: u8, one_system: bool, depth: bool, delete: bool, prune: bool, warn: bool, now: Stamp, before: Option<&'static [u8]> }

fn text(b: &[u8]) -> String { String::from_utf8_lossy(b).into_owned() }

/// A word of the expression; operators with how they were written.
enum Tok { Not(&'static [u8]), Open, Close, And(&'static [u8]), Or(&'static [u8]), Comma, Test(Test) }

/// Puts the words together.
struct Tree { t: std::iter::Peekable<std::vec::IntoIter<Tok>>, last: &'static [u8], op: Option<&'static [u8]> }

impl Tree {
    fn list(&mut self) -> Test {
        let mut v = vec![self.or()];
        while matches!(self.t.peek(), Some(Tok::Comma)) { self.t.next(); self.op = Some(b","); v.push(self.or()) }
        if v.len() == 1 { v.pop().unwrap() } else { Test::Comma(v) }
    }
    fn or(&mut self) -> Test {
        let mut v = vec![self.and()];
        while let Some(Tok::Or(w)) = self.t.peek() { self.op = Some(w); self.t.next(); v.push(self.and()) }
        if v.len() == 1 { v.pop().unwrap() } else { Test::Or(v) }
    }
    fn one(&mut self) -> Test {
        let op = self.op.take();
        match self.t.next() {
            None => die(1, format!("expected an expression after '{}'", text(self.last))),
            Some(Tok::Test(t)) => t,
            Some(Tok::Not(w)) => { self.op = Some(w); Test::Not(Box::new(self.one())) }
            Some(Tok::And(w) | Tok::Or(w)) => die(1, format!("invalid expression; you have used a binary operator '{}' with nothing before it.", text(w))),
            Some(Tok::Comma) => die(1, "invalid expression; you have used a binary operator ',' with nothing before it."),
            Some(Tok::Close) => match op {
                Some(w) => die(1, format!("expected an expression between '{}' and ')'", text(w))),
                None => die(1, "invalid expression; you have too many ')'"),
            },
            Some(Tok::Open) => {
                match self.t.peek() {
                    None => die(1, "invalid expression; expected to find a ')' but didn't see one. Perhaps you need an extra predicate after '('"),
                    Some(Tok::Close) => die(1, "invalid expression; empty parentheses are not allowed."),
                    _ => {}
                }
                let t = self.list();
                if !matches!(self.t.next(), Some(Tok::Close)) { die(1, "invalid expression; I was expecting to find a ')' somewhere but did not see one.") }
                t
            }
        }
    }
    fn and(&mut self) -> Test {
        let mut v = vec![self.one()];
        loop {
            match self.t.peek() {
                None | Some(Tok::Or(_) | Tok::Close | Tok::Comma) => break,
                Some(Tok::And(w)) => { self.op = Some(w); self.t.next(); }
                _ => {}
            }
            let t = self.one();
            // Names come first, as in GNU's: that matters behind `-prune`.
            let mut at = v.len();
            if named(&t) { while at > 0 && !acts(&v[at - 1]) && !named(&v[at - 1]) { at -= 1 } }
            v.insert(at, t);
        }
        if v.len() == 1 { v.pop().unwrap() } else { Test::And(v) }
    }
}

impl Parser {
    fn tokens(&mut self) -> Vec<Tok> {
        let mut v = Vec::new();
        while let Some(&w) = self.w.get(self.i) {
            v.push(match w {
                b"!" | b"-not" => Tok::Not(w), b"(" => Tok::Open, b")" => Tok::Close, b"-a" | b"-and" => Tok::And(w), b"-o" | b"-or" => Tok::Or(w), b"," => Tok::Comma,
                b"-daystart" => { self.day = true; self.i += 1; continue }
                _ => { let t = self.one(); v.push(Tok::Test(t)); continue }
            });
            self.before = Some(w);
            self.i += 1;
        }
        v
    }
    fn value(&mut self, of: &[u8]) -> &'static [u8] {
        self.i += 1;
        *self.w.get(self.i - 1).unwrap_or_else(|| die(1, format!("missing argument to `{}'", text(of))))
    }
    fn number(&mut self, of: &[u8]) -> Num {
        let v = self.value(of);
        let (how, d) = sign(v);
        Num(how, parse(d).unwrap_or_else(|| self.invalid(v, of)))
    }
    fn invalid(&self, v: &[u8], of: &[u8]) -> ! {
        die(1, format!("invalid argument `{}' to `{}'", text(v), text(of)))
    }
    fn file(&mut self, of: &[u8]) -> Dest {
        let name = self.value(of);
        if name == b"/dev/stdout" { return None }
        if let Some(i) = self.files.iter().position(|f| f.0 == name) { return Some(i) }
        let fd = if name == b"/dev/stderr" { 2 } else { create(name).unwrap_or_else(|e| die(1, [&quote(name)[..], b": ", error_text(e).as_bytes()].concat())) };
        self.files.push((name.to_vec(), Mutex::new(Out::to(fd, 1))));
        Some(self.files.len() - 1)
    }
    fn reference(&self, name: &'static [u8]) -> libc::stat {
        let r = if self.follow == b'P' { walk::lstat(name) } else { walk::stat(name).or_else(|_| walk::lstat(name)) };
        r.unwrap_or_else(|e| die(1, [&quote(name)[..], b": ", error_text(e).as_bytes()].concat()))
    }
    fn one(&mut self) -> Test {
        let w = self.w[self.i];
        self.i += 1;
        let global = matches!(w, b"-maxdepth" | b"-mindepth" | b"-depth" | b"-d" | b"-mount" | b"-xdev" | b"-ignore_readdir_race" | b"-noignore_readdir_race" | b"-noleaf");
        if global {
            if let Some(b) = self.before && self.warn {
                warn(format!("warning: you have specified the global option {0} after the argument {1}, but global options are not positional, i.e., {0} affects tests specified before it as well as those specified after it.  Please specify global options before other arguments.", text(w), text(b)));
            }
        } else if !matches!(w, b"-daystart" | b"-follow" | b"-nowarn" | b"-warn" | b"-regextype") { self.before = Some(w) }
        let now = secs(self.now);
        match w {
            b"-name" | b"-iname" => {
                let v = self.value(w);
                if self.warn && v != b"/" && v.contains(&b'/') {
                    let q = |b: &[u8]| text(&quote(b));
                    warn(format!("warning: {} matches against basenames only, but the given pattern contains a directory separator ({}), thus the expression will evaluate to false all the time.  Did you mean {}?", q(w), q(b"/"), q(if w == b"-name" { b"-wholename" } else { b"-iwholename" })));
                }
                Test::Name(if w == b"-name" { Glob::new(v) } else { Glob::any_case(v) })
            }
            b"-path" | b"-wholename" | b"-ipath" | b"-iwholename" => {
                let v = self.value(w);
                if self.warn && v.len() > 1 && v.ends_with(b"/") { warn(format!("warning: {} {} will not match anything because it ends with /.", text(w), text(v))) }
                Test::Path(if matches!(w, b"-path" | b"-wholename") { Glob::new(v) } else { Glob::any_case(v) })
            }
            b"-lname" => Test::Link(Glob::new(self.value(w))),
            b"-ilname" => Test::Link(Glob::any_case(self.value(w))),
            b"-regex" | b"-iregex" => {
                let v = self.value(w);
                let (p, extended) = match self.regex {
                    b"posix-basic" | b"posix-minimal-basic" | b"sed" | b"grep" | b"ed" => (v.to_vec(), false),
                    b"emacs" | b"findutils-default" => (from_emacs(v), true),
                    _ => (v.to_vec(), true),
                };
                let o = Opts { extended, icase: w == b"-iregex", utf8: utf8_locale(), ..Opts::default() };
                Test::Regex(Mutex::new(Re::new(&[&p], false, Whole::Line, false, o).unwrap_or_else(|e| die(1, format!("failed to compile regular expression '{}': {e}", text(v))))))
            }
            b"-regextype" => {
                let v = self.value(w);
                const KINDS: &[&str] = &["findutils-default", "ed", "emacs", "gnu-awk", "grep", "posix-awk", "awk", "posix-basic", "posix-egrep", "egrep", "posix-extended", "posix-minimal-basic", "sed"];
                if !KINDS.iter().any(|k| k.as_bytes() == v) {
                    die(1, [b"Unknown regular expression type ", &quote(v)[..], b"; valid types are ", KINDS.iter().map(|k| text(&quote(k.as_bytes()))).collect::<Vec<_>>().join(", ").as_bytes(), b"."].concat())
                }
                self.regex = v;
                Test::True
            }
            b"-type" | b"-xtype" => {
                let v = self.value(w);
                if v.is_empty() { die(1, format!("Arguments to {} should contain at least one letter", text(w))) }
                let mut kinds = Vec::new();
                for (i, k) in v.split(|b| *b == b',').enumerate() {
                    let k = match k {
                        b"f" => libc::DT_REG, b"d" => libc::DT_DIR, b"l" => libc::DT_LNK, b"p" => libc::DT_FIFO, b"s" => libc::DT_SOCK, b"b" => libc::DT_BLK, b"c" => libc::DT_CHR,
                        b"" => die(1, format!("Last file type in list argument to {} is missing, i.e., list is ending on: ','", text(w))),
                        [_] => die(1, format!("Unknown argument to {}: {}", text(w), text(k))),
                        _ => die(1, format!("Must separate multiple arguments to {} using: ','", text(w))),
                    };
                    let _ = i;
                    if kinds.contains(&k) { die(1, format!("Duplicate file type '{}' in the argument list to {}.", letter(k) as char, text(w))) }
                    kinds.push(k);
                }
                Test::Kind(kinds, w == b"-xtype")
            }
            b"-true" => Test::True, b"-false" => Test::False,
            b"-prune" => { self.prune = true; Test::Prune }
            b"-quit" => { self.serial = true; Test::Quit }
            b"-empty" => Test::Empty,
            b"-executable" => Test::May(libc::X_OK), b"-readable" => Test::May(libc::R_OK), b"-writable" => Test::May(libc::W_OK),
            b"-links" => Test::Links(self.number(w)), b"-inum" => Test::Inode(self.number(w)), b"-uid" => Test::User(self.number(w)), b"-gid" => Test::Group(self.number(w)),
            b"-nouser" => Test::NoUser, b"-nogroup" => Test::NoGroup,
            b"-user" | b"-group" => {
                let v = self.value(w);
                let user = w == b"-user";
                let id = lookup(if user { "passwd" } else { "group" }, v).or_else(|| parse(v)).unwrap_or_else(|| {
                    if v.is_empty() { die(1, format!("argument to {} is empty, but should be a {} name", text(w), if user { "user" } else { "group" })) }
                    if user { die(1, [&quote(v)[..], b" is not the name of a known user"].concat()) }
                    die(1, [&quote(v)[..], b" is not the name of an existing group"].concat())
                });
                if user { Test::User(Num(Ordering::Equal, id)) } else { Test::Group(Num(Ordering::Equal, id)) }
            }
            b"-size" => {
                let v = self.value(w);
                let (d, unit) = match v.last() {
                    Some(b'0'..=b'9') => (v, 512), None => die(1, "invalid null argument to -size"),
                    Some(c) => (&v[..v.len() - 1], match c { b'b' => 512, b'c' => 1, b'w' => 2, b'k' => 1024, b'M' => 1 << 20, b'G' => 1 << 30, c => die(1, format!("invalid -size type `{}'", *c as char)) }),
                };
                let (how, d) = sign(d);
                Test::Size(Num(how, parse(d).unwrap_or_else(|| die(1, format!("Invalid argument `{}' to -size", text(v))))), unit)
            }
            b"-amin" | b"-cmin" | b"-mmin" | b"-atime" | b"-ctime" | b"-mtime" => {
                let v = self.value(w);
                let (how, d) = sign(v);
                let n: f64 = std::str::from_utf8(d).ok().and_then(|d| d.parse().ok()).filter(|_| d.first().is_some_and(|c| c.is_ascii_digit() || *c == b'.')).unwrap_or_else(|| self.invalid(v, w));
                let days = w.ends_with(b"time");
                let unit = if days { 86400.0 } else { 60.0 };
                // As in GNU's, down to the second that is missing.
                let mut from = if !days { if self.day { self.midnight() + 86400.0 } else { now } } else if self.day { self.midnight() } else { now - 86400.0 };
                if days && how == Ordering::Less { from += 86399.0 }
                Test::Age(w[1], how, from - n * unit, unit)
            }
            b"-used" => { let v = self.value(w); let (how, d) = sign(v); Test::Used(how, std::str::from_utf8(d).ok().and_then(|d| d.parse().ok()).unwrap_or_else(|| self.invalid(v, w))) }
            b"-newer" | b"-anewer" | b"-cnewer" => {
                let v = self.value(w);
                let s = self.reference(v);
                Test::Newer(match w { b"-anewer" => b'a', b"-cnewer" => b'c', _ => b'm' }, stamp(&s, b'm'))
            }
            [b'-', b'n', b'e', b'w', b'e', b'r', x @ (b'a' | b'B' | b'c' | b'm'), y @ (b'a' | b'B' | b'c' | b'm' | b't')] => {
                let v = self.value(w);
                let t = match y {
                    b't' => date(v).unwrap_or_else(|| die(1, [b"I cannot figure out how to interpret ", &quote(v)[..], b" as a date or time"].concat())),
                    b'B' => { self.reference(v); born(v).unwrap_or_else(|| die(1, [b"Cannot obtain birth time of file ", &quote(v)[..]].concat())) }
                    _ => stamp(&self.reference(v), *y),
                };
                Test::Newer(*x, t)
            }
            b"-samefile" => { let v = self.value(w); Test::Same(walk::id(&self.reference(v))) }
            b"-perm" => {
                let v = self.value(w);
                let (how, m) = match v.first() { Some(c @ (b'-' | b'/')) => (*c, &v[1..]), _ => (0, v) };
                let (a, b) = perm(m).unwrap_or_else(|| die(1, [b"invalid mode ", &quote(v)[..]].concat()));
                if how == b'/' && a == 0 { warn(format!("warning: you have specified a mode pattern {} (which is equivalent to /000). The meaning of -perm /000 has now been changed to be consistent with -perm -000; that is, while it used to match no files, it now matches all files.", text(v))) }
                Test::Perm(how, a, b)
            }
            b"-fstype" => Test::System(self.value(w).to_vec()),
            b"-context" => { self.value(w); Test::False }
            b"-print" => { self.acts = true; Test::Print(None, b'\n') }
            b"-print0" => { self.acts = true; Test::Print(None, 0) }
            b"-fprint" => { self.acts = true; Test::Print(self.file(w), b'\n') }
            b"-fprint0" => { self.acts = true; Test::Print(self.file(w), 0) }
            b"-printf" => { self.acts = true; let f = self.value(w); let f = self.format(f); self.serial |= f.iter().any(|f| matches!(f, Field::Stop)); Test::Printf(None, f) }
            b"-fprintf" => { self.acts = true; let d = self.file(w); let f = self.value(w); Test::Printf(d, self.format(f)) }
            b"-ls" | b"-fls" => { self.acts = true; self.serial = true; let d = if w == b"-fls" { self.file(w) } else { None }; Test::List(d, Mutex::new([9, 6, 3, 8, 8, 8])) }
            b"-delete" => { self.acts = true; self.serial = true; self.delete = true; Test::Delete }
            b"-exec" | b"-execdir" | b"-ok" | b"-okdir" => {
                self.acts = true;
                self.serial = true;
                let name = std::str::from_utf8(w).unwrap();
                let ask = name.starts_with("-ok");
                let from = self.i;
                let mut many = false;
                if self.w.get(from) == Some(&&b";"[..]) { self.invalid(b";", w) }
                loop {
                    let Some(a) = self.w.get(self.i) else { die(1, format!("missing argument to `{name}'")) };
                    if *a == b";" { break }
                    if *a == b"+" && !ask && self.i > from && self.w[self.i - 1] == b"{}" { many = true; break }
                    self.i += 1;
                }
                let mut words = self.w[from..self.i].to_vec();
                self.i += 1;
                if words.is_empty() { die(1, format!("missing argument to `{name}'")) }
                if many {
                    words.pop();
                    if words.iter().any(|w| *w == b"{}") { die(1, format!("Only one instance of {{}} is supported with {name} ... +")) }
                    if words.is_empty() { die(1, format!("invalid argument `{{}}' to `{name}'")) }
                }
                Test::Exec(Box::new(Exec { words, many, dir: name.ends_with("dir"), ask, waiting: Mutex::default() }))
            }
            b"-maxdepth" | b"-mindepth" => {
                let v = self.value(w);
                let n = parse(v).unwrap_or_else(|| die(1, format!("Expected a positive decimal integer argument to {}, but got {}", text(w), text(&quote(v))))) as usize;
                if w == b"-maxdepth" { self.max = n } else { self.min = n }
                Test::True
            }
            b"-depth" | b"-d" => { self.depth = true; Test::True }
            b"-follow" => { self.follow = b'L'; Test::True }
            b"-xdev" | b"-mount" => { self.one_system = true; Test::True }
            b"-warn" => { self.warn = true; Test::True }
            b"-nowarn" => { self.warn = false; Test::True }
            b"-noleaf" | b"-ignore_readdir_race" | b"-noignore_readdir_race" => Test::True,
            b"-help" | b"--help" => crate::help::help(),
            b"-version" | b"--version" => crate::help::version(),
            _ if w.starts_with(b"-") => die(1, format!("unknown predicate `{}'", text(w))),
            _ => {
                warn(format!("paths must precede expression: `{}'", text(w)));
                if self.i >= 3 && matches!(self.w[self.i - 3], b"-name" | b"-iname" | b"-path" | b"-ipath" | b"-wholename" | b"-iwholename" | b"-lname" | b"-ilname") && std::fs::symlink_metadata(std::ffi::OsStr::from_bytes(w)).is_ok() {
                    warn(format!("possible unquoted pattern after predicate `{}'?", text(self.w[self.i - 3])));
                }
                exit(1)
            }
        }
    }
    fn midnight(&self) -> f64 {
        let mut t = local_time(self.now.0);
        (t.tm_sec, t.tm_min, t.tm_hour, t.tm_isdst) = (0, 0, 0, -1);
        unsafe { libc::mktime(&mut t) as f64 }
    }
    fn format(&mut self, f: &[u8]) -> Vec<Field> {
        let (mut v, mut t, mut i) = (Vec::new(), Vec::new(), 0);
        while i < f.len() {
            let c = f[i];
            i += 1;
            if c == b'\\' {
                let Some(&n) = f.get(i) else { warn("warning: escape `\\' followed by nothing at all"); t.push(c); break };
                i += 1;
                match n {
                    b'a' => t.push(7), b'b' => t.push(8), b'f' => t.push(12), b'n' => t.push(10), b'r' => t.push(13), b't' => t.push(9), b'v' => t.push(11), b'\\' => t.push(b'\\'),
                    b'c' => { v.push(Field::Text(std::mem::take(&mut t))); v.push(Field::Stop); return v }
                    b'0'..=b'7' => {
                        let k = f[i - 1..].iter().take(3).take_while(|c| matches!(c, b'0'..=b'7')).count();
                        t.push(f[i - 1..i - 1 + k].iter().fold(0u32, |n, d| n * 8 + (d - b'0') as u32) as u8);
                        i += k - 1;
                    }
                    n => { warn(format!("warning: unrecognized escape `\\{}'", n as char)); t.extend([b'\\', n]) }
                }
                continue;
            }
            if c != b'%' { t.push(c); continue }
            if f.get(i) == Some(&b'%') { t.push(b'%'); i += 1; continue }
            let begin = i - 1;
            let (mut left, mut zero, mut alt, mut plus) = (false, false, false, 0);
            while let Some(x) = f.get(i) { match x { b'-' => left = true, b'0' => zero = true, b'#' => alt = true, b'+' => plus = b'+', b' ' => plus = plus.max(b' '), _ => break } i += 1 }
            let num = |i: &mut usize| { let from = *i; while f.get(*i).is_some_and(u8::is_ascii_digit) { *i += 1 } parse(&f[from..*i]).unwrap_or(0) as usize };
            let width = num(&mut i);
            let precision = if f.get(i) == Some(&b'.') { i += 1; Some(num(&mut i)) } else { None };
            let Some(&what) = f.get(i) else { die(1, "error: % at end of format string") };
            i += 1;
            let mut sub = 0;
            match what {
                b'A' | b'B' | b'C' | b'T' => {
                    let Some(&s) = f.get(i) else { die(1, format!("error: the format directive `%{}' is incomplete", what as char)) };
                    sub = s;
                    i += 1;
                }
                b'a' | b'b' | b'c' | b'd' | b'D' | b'f' | b'F' | b'g' | b'G' | b'h' | b'H' | b'i' | b'k' | b'l' | b'm' | b'M' | b'n' | b'p' | b'P' | b's' | b'S' | b't' | b'u' | b'U' | b'y' | b'Y' | b'Z' => {}
                b'{' | b'[' | b'(' => die(1, format!("error: the format directive `%{}' is reserved for future use", what as char)),
                _ => { warn(format!("warning: unrecognized format directive `%{}'", what as char)); t.extend_from_slice(&f[begin..i]); continue }
            }
            if !t.is_empty() { v.push(Field::Text(std::mem::take(&mut t))) }
            v.push(Field::Value { left, zero, alt, sign: plus, width, precision, what, sub });
        }
        if !t.is_empty() { v.push(Field::Text(t)) }
        v
    }
}

fn sign(v: &[u8]) -> (Ordering, &[u8]) {
    match v.first() { Some(b'+') => (Ordering::Greater, &v[1..]), Some(b'-') => (Ordering::Less, &v[1..]), _ => (Ordering::Equal, v) }
}

fn named(t: &Test) -> bool {
    match t { Test::Name(_) | Test::Path(_) => true, Test::Not(t) => named(t), _ => false }
}

fn acts(t: &Test) -> bool {
    match t {
        Test::Print(..) | Test::Printf(..) | Test::List(..) | Test::Exec(_) | Test::Delete | Test::Quit | Test::Prune => true,
        Test::Not(t) => acts(t),
        Test::And(v) | Test::Or(v) | Test::Comma(v) => v.iter().any(acts),
        _ => false,
    }
}

/// Emacs' patterns have some operators the other way round.
fn from_emacs(p: &[u8]) -> Vec<u8> {
    let (mut v, mut i) = (Vec::new(), 0);
    while i < p.len() {
        match p[i] {
            b'\\' if i + 1 < p.len() => { i += 1; if matches!(p[i], b'(' | b')' | b'|') { v.push(p[i]) } else { v.extend([b'\\', p[i]]) } }
            c @ (b'(' | b')' | b'|' | b'{' | b'}') => v.extend([b'\\', c]),
            b'[' => {
                let mut end = i + 1;
                if p.get(end) == Some(&b'^') { end += 1 }
                if p.get(end) == Some(&b']') { end += 1 }
                while end < p.len() && p[end] != b']' { if p[end] == b'[' && p.get(end + 1) == Some(&b':') { end += 2; while end < p.len() && p[end] != b']' { end += 1 } } end += 1 }
                v.extend_from_slice(&p[i..(end + 1).min(p.len())]);
                i = end;
            }
            c => v.push(c),
        }
        i += 1;
    }
    v
}

fn lookup(kind: &str, name: &[u8]) -> Option<u64> {
    let find = |t: &[u8]| t.split(|b| *b == b'\n').find_map(|l| { let mut f = l.split(|b| *b == b':'); if f.next() != Some(name) || name.is_empty() { return None } parse(f.nth(1)?) });
    find(&std::fs::read(format!("/etc/{kind}")).unwrap_or_default()).or_else(|| {
        let more = std::fs::read_to_string("/etc/nsswitch.conf").is_ok_and(|t| t.lines().any(|l| l.starts_with(kind) && l.split_whitespace().skip(1).any(|w| !matches!(w, "files" | "compat" | "systemd"))));
        if !more || parse(name).is_some() { return None }
        find(&std::process::Command::new("getent").arg(kind).arg(std::ffi::OsStr::from_bytes(name)).output().ok()?.stdout)
    })
}

/// What `date -d` makes of it: it knows all the ways to write a time.
fn date(v: &[u8]) -> Option<Stamp> {
    let o = std::process::Command::new("date").arg("-d").arg(std::ffi::OsStr::from_bytes(v)).arg("+%s %N").stderr(std::process::Stdio::null()).output().ok().filter(|o| o.status.success())?;
    let t = String::from_utf8(o.stdout).ok()?;
    let (s, n) = t.trim().split_once(' ')?;
    Some((s.parse().ok()?, n.parse().ok()?))
}

/// `644`, `u=rw,go+r`: the bits for files and for folders.
fn perm(m: &[u8]) -> Option<(u32, u32)> {
    if m.is_empty() { return None }
    if m[0].is_ascii_digit() {
        if !m.iter().all(|c| matches!(c, b'0'..=b'7')) { return None }
        let n = m.iter().fold(0u32, |n, d| n.saturating_mul(8).saturating_add((d - b'0') as u32));
        return (n <= 0o7777).then_some((n, n));
    }
    let mut bits = (0u32, 0u32);
    for part in m.split(|b| *b == b',') {
        let n = part.iter().position(|c| !matches!(c, b'u' | b'g' | b'o' | b'a'))?;
        let mut who = 0;
        for c in &part[..n] { who |= match c { b'u' => 0o4700, b'g' => 0o2070, b'o' => 0o1007, _ => 0o7777 } }
        if who == 0 { who = 0o7777 }
        let mut i = n;
        while i < part.len() {
            let op = part[i];
            if !matches!(op, b'+' | b'-' | b'=') { return None }
            i += 1;
            for (b, folder) in [(&mut bits.0, false), (&mut bits.1, true)] {
                let mut add = 0;
                for c in part[i..].iter().take_while(|c| !matches!(c, b'+' | b'-' | b'=')) {
                    add |= match c {
                        b'r' => 0o444, b'w' => 0o222, b'x' => 0o111, b'X' => if folder || *b & 0o111 != 0 { 0o111 } else { 0 }, b's' => 0o6000, b't' => 0o1000,
                        b'u' => (*b >> 6 & 7) * 0o111, b'g' => (*b >> 3 & 7) * 0o111, b'o' => (*b & 7) * 0o111, _ => return None,
                    };
                }
                let add = add & who;
                match op { b'+' => *b |= add, b'-' => *b &= !add, _ => *b = *b & !who | add }
            }
            while i < part.len() && !matches!(part[i], b'+' | b'-' | b'=') { i += 1 }
        }
    }
    Some(bits)
}

pub fn find(args: &[&'static [u8]]) -> i32 {
    let (mut i, mut follow) = (0, b'P');
    while let Some(a) = args.get(i) {
        match *a {
            b"-P" | b"-H" | b"-L" => follow = a[1],
            b"-D" => i += 1,
            a if a.starts_with(b"-O") => if parse(&a[2..]).is_none() { die(1, "The -O option must be immediately followed by a decimal integer") },
            b"--" => { i += 1; break }
            _ => break,
        }
        i += 1;
    }
    let args = &args[i.min(args.len())..];
    let n = args.iter().position(|a| (a.starts_with(b"-") && a.len() > 1) || matches!(*a, b"(" | b"!")).unwrap_or(args.len());
    let (starts, rest) = args.split_at(n);
    let mut starts = starts.to_vec();
    let mut w = rest.to_vec();
    if let Some(k) = w.iter().position(|a| *a == b"-files0-from") {
        let Some(f) = w.get(k + 1).copied() else { die(1, "missing argument to `-files0-from'") };
        if !starts.is_empty() { warn(format!("extra operand {}", text(&quote(starts[0])))); say(b"find: file operands cannot be combined with -files0-from\n"); return 1 }
        starts = names_from(f, 1);
        w.drain(k..k + 2);
        if starts.is_empty() { return 0 }
    }
    if starts.is_empty() { starts.push(b".") }
    walk::set_locale();
    let mut p = Parser {
        w, i: 0, acts: false, serial: false, regex: b"emacs", day: false, files: Vec::new(), min: 0, max: usize::MAX, follow, one_system: false, depth: false, delete: false, prune: false,
        warn: unsafe { libc::isatty(0) } == 1 && var("POSIXLY_CORRECT").is_none(), now: now(), before: None,
    };
    let t = p.tokens();
    let mut test = if t.is_empty() && p.w.iter().all(|w| *w == b"-daystart") { Test::True } else {
        let mut tree = Tree { t: t.into_iter().peekable(), last: p.w.last().unwrap(), op: None };
        let t = tree.list();
        if tree.t.next().is_some() { die(1, "you have too many ')'") }
        t
    };
    if !p.acts { test = match test { Test::And(mut v) => { v.push(Test::Print(None, b'\n')); Test::And(v) } t => Test::And(vec![t, Test::Print(None, b'\n')]) } }
    if p.delete {
        if p.prune && !p.depth { die(1, "The -delete action automatically turns on -depth, but -prune does nothing when -depth is in effect.  If you want to carry on anyway, just explicitly use the -depth option.") }
        p.depth = true;
    }
    let tty = unsafe { libc::isatty(1) } == 1;
    // What goes to files isn't put in order later.
    let serial = p.serial || p.depth || !p.files.is_empty();
    let job = Job {
        by_folder: by_folder(&test), level: Default::default(), test, min: p.min, max: p.max, follow: p.follow, one_system: p.one_system, depth: p.depth, tty, files: p.files, names: Mutex::default(), now: p.now, failed: AtomicBool::new(false), out: Mutex::new(Out::new(1)),
    };
    for s in starts {
        let mut piece = Piece::default();
        let st = match job.look(s, 0) { Ok(st) => st, Err(e) => { job.complain(s, e, &mut piece); job.show(&mut piece); continue } };
        let bare = trimmed(s);
        let name = if bare == b"/" { bare } else { base(bare) };
        let kind = walk::kind(&st);
        if serial {
            if !job.walk(s, name, s.len(), kind, Some(st), 0, &mut Vec::new(), &mut Vec::new()) { break }
            continue;
        }
        let into = job.entry(s, name, s.len(), kind, Some(st), 0, &mut piece).0;
        job.show(&mut piece);
        if into { walk::run(&job, vec![Node::below(s.to_vec(), 0, vec![s.to_vec()], Vec::new())], &mut job.out.lock().unwrap()) }
    }
    job.out.lock().unwrap().flush();
    job.rest(&job.test, false);
    for f in &job.files { f.1.lock().unwrap().flush() }
    job.failed.load(Relaxed) as i32
}
