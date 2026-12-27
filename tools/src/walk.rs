//! Walks folders on all cores and still gives the output in the order of a walk by one: that of the folders' entries,
//! as GNU's grep and find have it.
use crate::util::*;
use std::cell::UnsafeCell;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};

pub struct Entry {
    pub name: Vec<u8>,
    /// DT_DIR and so on, never DT_UNKNOWN.
    pub kind: u8,
    ino: u64,
}

pub fn join(dir: &[u8], name: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(dir.len() + name.len() + 1);
    p.extend_from_slice(dir);
    if !dir.is_empty() && !dir.ends_with(b"/") { p.push(b'/') }
    p.extend_from_slice(name);
    p
}

/// A folder's entries without `.` and `..`, in the folder's own order.
pub fn entries(path: &[u8], space: &mut Vec<u8>) -> Result<Vec<Entry>, i32> {
    read(path, space, false)
}

pub fn entries_all(path: &[u8], space: &mut Vec<u8>) -> Result<Vec<Entry>, i32> {
    read(path, space, true)
}

fn read(path: &[u8], space: &mut Vec<u8>, all: bool) -> Result<Vec<Entry>, i32> {
    let c = CString::new(if path.is_empty() { b"." } else { path }).unwrap();
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
    if fd < 0 { return Err(errno()) }
    space.resize(1 << 15, 0);
    let mut found = Vec::new();
    let end = loop {
        let n = unsafe { libc::syscall(libc::SYS_getdents64, fd, space.as_mut_ptr(), space.len()) };
        // (ENOENT: the folder was removed, so it is empty.)
        if n <= 0 { break if n < 0 && errno() != libc::ENOENT { Err(errno()) } else { Ok(()) } }
        let mut at = 0;
        while at < n as usize {
            // u64 inode, i64 offset, u16 length, u8 kind, name with a zero at its end
            let e = &space[at..];
            let len = u16::from_ne_bytes([e[16], e[17]]) as usize;
            let name = &e[19..len];
            let name = &name[..memchr::memchr(0, name).unwrap_or(name.len())];
            if all || (name != b"." && name != b"..") {
                found.push(Entry { name: name.to_vec(), kind: e[18], ino: u64::from_ne_bytes(e[..8].try_into().unwrap()) });
            }
            at += len;
        }
    };
    // Very large folders are read in the order of the inodes, as GNU does, except where that is of no use.
    if found.len() > 10000 && !all {
        let mut fs = unsafe { std::mem::zeroed::<libc::statfs>() };
        if unsafe { libc::fstatfs(fd, &mut fs) } == 0 && !matches!(fs.f_type as i64, 0x01021994 | 0x6969) { found.sort_by_key(|e| e.ino) }
    }
    unsafe { libc::close(fd) };
    end?;
    for e in found.iter_mut().filter(|e| e.kind == libc::DT_UNKNOWN) { e.kind = kind_of(&join(path, &e.name)).unwrap_or(libc::DT_REG) }
    Ok(found)
}

pub fn lstat(path: &[u8]) -> Result<libc::stat, i32> {
    let c = CString::new(path).map_err(|_| libc::EINVAL)?;
    let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::lstat(c.as_ptr(), &mut st) } < 0 { Err(errno()) } else { Ok(st) }
}

pub fn stat(path: &[u8]) -> Result<libc::stat, i32> {
    let c = CString::new(path).map_err(|_| libc::EINVAL)?;
    let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::stat(c.as_ptr(), &mut st) } < 0 { Err(errno()) } else { Ok(st) }
}

/// The kinds in a folder are the ones of the mode, shifted.
pub fn kind(st: &libc::stat) -> u8 {
    ((st.st_mode & libc::S_IFMT) >> 12) as u8
}

pub fn id(st: &libc::stat) -> (u64, u64) {
    (st.st_dev as u64, st.st_ino as u64)
}

pub fn kind_of(path: &[u8]) -> Result<u8, i32> {
    lstat(path).map(|st| kind(&st))
}

/// What a piece of work gives: text, and in between what has to come at that place.
#[derive(Default)]
pub struct Piece {
    pub text: Vec<u8>,
    pub marks: Vec<(usize, Mark)>,
}

pub enum Mark {
    /// Goes to standard error.
    Error(Vec<u8>),
    /// `--`, if anything was printed before.
    Separator,
    /// Counts as if something had been printed.
    Used,
    Node(Arc<Node>),
}

impl Piece {
    pub fn mark(&mut self, m: Mark) {
        self.marks.push((self.text.len(), m));
    }
}

pub struct Node {
    pub path: Vec<u8>,
    pub depth: usize,
    /// Files in the folder `path`, or none: then it is about the folder itself.
    pub files: Vec<Vec<u8>>,
    /// The folders above, where links are followed: to notice when one leads back up.
    pub above: Vec<(u64, u64)>,
    state: AtomicU32,
    piece: UnsafeCell<Piece>,
}

unsafe impl Sync for Node {}

const NEW: u32 = 0;
const TAKEN: u32 = 1;
const DONE: u32 = 2;

impl Node {
    pub fn new(path: Vec<u8>, depth: usize, files: Vec<Vec<u8>>) -> Arc<Node> {
        Node::below(path, depth, files, Vec::new())
    }
    pub fn below(path: Vec<u8>, depth: usize, files: Vec<Vec<u8>>, above: Vec<(u64, u64)>) -> Arc<Node> {
        Arc::new(Node { path, depth, files, above, state: AtomicU32::new(NEW), piece: UnsafeCell::default() })
    }
}

pub trait Work: Sync {
    type Local;
    fn local(&self) -> Self::Local;
    fn run(&self, local: &mut Self::Local, node: &Node, piece: &mut Piece);
    /// What stands between groups of lines.
    fn separator(&self) -> &[u8] { b"" }
}

#[derive(Default)]
struct Shared {
    todo: Mutex<Vec<Arc<Node>>>,
    more: Condvar,
    ready: Mutex<()>,
    done: Condvar,
    waiting: AtomicBool,
    end: AtomicBool,
}

fn take(n: &Node) -> bool {
    n.state.compare_exchange(NEW, TAKEN, AcqRel, Relaxed).is_ok()
}

/// Does the work of a node; its children go on the pile, the first one on top.
fn work<W: Work>(w: &W, s: &Shared, local: &mut W::Local, n: &Node) -> usize {
    let piece = unsafe { &mut *n.piece.get() };
    w.run(local, n, piece);
    let mut left = 0;
    if piece.marks.iter().any(|m| matches!(m.1, Mark::Node(_))) {
        let mut todo = s.todo.lock().unwrap();
        for (_, m) in piece.marks.iter().rev() { if let Mark::Node(c) = m { todo.push(c.clone()) } }
        left = todo.len();
        drop(todo);
        s.more.notify_all();
    }
    n.state.store(DONE, Release);
    left
}

/// Prints everything below the nodes in order. Nothing else may write to `out` meanwhile.
pub fn run<W: Work>(w: &W, start: Vec<Arc<Node>>, out: &mut Out) {
    let s = Shared::default();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|scope| {
        let mut local = w.local();
        let mut threads = cores < 2;
        let mut did = 0;
        let mut printed = false;
        // The way down to where the output is: a node and the next of its marks.
        let mut stack: Vec<(Arc<Node>, usize, usize)> = Vec::new();
        for first in start {
            stack.push((first, 0, 0));
            while let Some((n, mark, at)) = stack.pop() {
                if mark == 0 && at == 0 && n.state.load(Acquire) != DONE {
                    if take(&n) {
                        let left = work(w, &s, &mut local, &n);
                        did += 1;
                        // Threads cost more than they bring as long as it may be a few files.
                        if !threads && did > 3 && left > 7 {
                            threads = true;
                            for _ in 1..cores {
                                scope.spawn(|| {
                                    let mut local = w.local();
                                    loop {
                                        let mut todo = s.todo.lock().unwrap();
                                        let n = loop {
                                            if s.end.load(Relaxed) { return }
                                            if let Some(n) = todo.pop() { break n }
                                            todo = s.more.wait(todo).unwrap();
                                        };
                                        drop(todo);
                                        if take(&n) {
                                            work(w, &s, &mut local, &n);
                                            if s.waiting.load(SeqCst) { drop(s.ready.lock().unwrap()); s.done.notify_one() }
                                        }
                                    }
                                });
                            }
                        }
                    } else {
                        let mut g = s.ready.lock().unwrap();
                        s.waiting.store(true, SeqCst);
                        // The time limit only guards against a wake-up that came between the two looks.
                        while n.state.load(SeqCst) != DONE { g = s.done.wait_timeout(g, std::time::Duration::from_millis(1)).unwrap().0 }
                        s.waiting.store(false, SeqCst);
                    }
                }
                let piece = unsafe { &mut *n.piece.get() };
                let to = piece.marks.get(mark).map_or(piece.text.len(), |m| m.0);
                if to > at {
                    out.put(&piece.text[at..to]);
                    printed = true;
                }
                if mark >= piece.marks.len() {
                    *piece = Piece::default();
                    continue;
                }
                let m = std::mem::replace(&mut piece.marks[mark].1, Mark::Separator);
                stack.push((n, mark + 1, to));
                match m {
                    Mark::Error(e) => { out.flush(); let _ = write_all(2, &e); }
                    Mark::Separator => if printed { out.put(w.separator()) },
                    Mark::Used => printed = true,
                    Mark::Node(c) => stack.push((c, 0, 0)),
                }
            }
        }
        // Under the lock, or a thread about to wait would miss it.
        let todo = s.todo.lock().unwrap();
        s.end.store(true, SeqCst);
        drop(todo);
        s.more.notify_all();
    });
}

/// A pattern for file names; the usual kinds without fnmatch.
pub enum Glob {
    Same(Vec<u8>),
    Starts(Vec<u8>),
    Ends(Vec<u8>),
    Has(memchr::memmem::Finder<'static>),
    Any(CString, i32),
}

impl Glob {
    pub fn new(p: &[u8]) -> Glob {
        let special = |b: &[u8]| b.iter().any(|b| matches!(b, b'*' | b'?' | b'[' | b'\\'));
        let (a, b) = (p.strip_prefix(b"*"), p.strip_suffix(b"*"));
        if !special(p) { return Glob::Same(p.to_vec()) }
        if let Some(m) = a.and_then(|a| a.strip_suffix(b"*")) { if !special(m) { return Glob::Has(memchr::memmem::Finder::new(m).into_owned()) } }
        if let Some(a) = a { if !special(a) { return Glob::Ends(a.to_vec()) } }
        if let Some(b) = b { if !special(b) { return Glob::Starts(b.to_vec()) } }
        Glob::Any(cstr(p), 0)
    }
    /// Without regard to case.
    pub fn any_case(p: &[u8]) -> Glob {
        Glob::Any(cstr(p), libc::FNM_CASEFOLD)
    }
    pub fn fits(&self, name: &[u8]) -> bool {
        match self {
            Glob::Same(p) => name == p,
            Glob::Starts(p) => name.starts_with(p),
            Glob::Ends(p) => name.ends_with(p),
            Glob::Has(p) => p.find(name).is_some(),
            Glob::Any(p, flags) => unsafe { libc::fnmatch(p.as_ptr(), cstr(name).as_ptr(), *flags) == 0 },
        }
    }
}

/// Lets fnmatch take characters for `?` and `[...]`, as GNU's does in a UTF-8 locale.
pub fn set_locale() {
    if utf8_locale() { unsafe { libc::setlocale(libc::LC_CTYPE, c"C.UTF-8".as_ptr()) }; }
}
