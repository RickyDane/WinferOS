//! What `sort` does when its input is bigger than the memory it may use: parts of it are sorted into runs in a temporary
//! file, which are merged then. How lines are ordered comes from sort.rs, and is the same here and in memory.
use crate::util::*;
use memchr::memchr;
use std::cmp::Ordering::{self, *};
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// A line with what is compared of it.
pub type Entry<K> = (K, &'static [u8]);

/// The same bytes without their lifetime. Whoever calls this drops the line before its buffer changes.
pub fn forever(l: &[u8]) -> &'static [u8] {
    unsafe { std::slice::from_raw_parts(l.as_ptr(), l.len()) }
}

/// How much is read of a run, or written to one, at a time.
pub const BLOCK: usize = 1 << 20;

/// How many bytes may be used without bringing the machine, or the cgroup, to its limit: three quarters of what is free.
pub fn free_memory() -> usize {
    let text = |f: &str| std::fs::read_to_string(f).unwrap_or_default();
    let field = |t: &str, name: &str| t.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<usize>().ok());
    let mut free = field(&text("/proc/meminfo"), "MemAvailable:").map_or(1 << 30, |k| k << 10);
    // A limit can be anywhere on the way up. What is cached of files can go.
    let own = text("/proc/self/cgroup");
    let mut dir = own.lines().find_map(|l| l.strip_prefix("0::"));
    while let Some(d) = dir {
        let at = |f: &str| text(&format!("/sys/fs/cgroup{}/{f}", d.trim_end_matches('/')));
        for limit in ["memory.max", "memory.high"] {
            let Ok(max) = at(limit).trim().parse::<usize>() else { continue };
            let stat = at("memory.stat");
            let cached = field(&stat, "inactive_file ").unwrap_or(0) + field(&stat, "active_file ").unwrap_or(0);
            free = free.min((max + cached).saturating_sub(at("memory.current").trim().parse().unwrap_or(0)));
        }
        dir = d.rfind('/').filter(|_| d.len() > 1).map(|i| &d[..i.max(1)]);
    }
    for limit in [libc::RLIMIT_AS, libc::RLIMIT_DATA] {
        let mut r = unsafe { std::mem::zeroed::<libc::rlimit>() };
        if unsafe { libc::getrlimit(limit, &mut r) } == 0 && r.rlim_cur != libc::RLIM_INFINITY { free = free.min(r.rlim_cur as usize / 2) }
    }
    free / 4 * 3
}

/// What a buffer holds when a long line makes it grow. All together may be as much as was free before they were large (later it
/// doesn't show, as compressed swap takes memory, too): an error is better than being killed.
#[derive(Default)]
pub struct Held(usize);

static HELD: AtomicUsize = AtomicUsize::new(0);

impl Held {
    pub fn grow(&mut self, size: usize) {
        static LIMIT: OnceLock<usize> = OnceLock::new();
        if size < 1 << 24 || size <= self.0 { return }
        let all = HELD.fetch_add(size - self.0, Relaxed) + size - self.0;
        self.0 = size;
        if all > *LIMIT.get_or_init(|| all + free_memory()) { exhausted() }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        HELD.fetch_sub(self.0, Relaxed);
    }
}

pub fn exhausted() -> ! {
    die(2, "memory exhausted")
}

/// The folder for temporary files: the first -T, else $TMPDIR, else /tmp; but the last two not if what is in there takes memory.
fn folder(given: Option<&'static [u8]>) -> &'static [u8] {
    const TMPFS: i64 = 0x0102_1994;
    given.unwrap_or_else(|| {
        let dir = var("TMPDIR").filter(|d| !d.is_empty()).unwrap_or(b"/tmp");
        let mut s = unsafe { std::mem::zeroed::<libc::statfs>() };
        let in_memory = unsafe { libc::statfs(cstr(dir).as_ptr(), &mut s) } == 0 && s.f_type as i64 == TMPFS;
        if in_memory && unsafe { libc::access(c"/var/tmp".as_ptr(), libc::W_OK) } == 0 { b"/var/tmp" } else { dir }
    })
}

/// A file without a name, which is gone with the last one who uses it, however that ends.
fn unnamed(dir: &[u8]) -> In {
    // O_TMPFILE, which the libc crate has no name for on musl.
    let mut fd = unsafe { libc::open(cstr(dir).as_ptr(), 0o20000000 | libc::O_DIRECTORY | libc::O_RDWR | libc::O_CLOEXEC, 0o600) };
    if fd < 0 && matches!(errno(), libc::EOPNOTSUPP | libc::EISDIR | libc::EINVAL) {
        let name = cstr(&[dir, b"/sortXXXXXX"].concat()).into_raw();
        fd = unsafe { libc::mkostemp(name, libc::O_CLOEXEC) };
        if fd >= 0 { unsafe { libc::unlink(name) }; }
    }
    if fd < 0 { die(2, [b"cannot create temporary file in ", &quoted(dir)[..], b": ", error_text(errno()).as_bytes()].concat()) }
    In { fd, regular: true, dir: false, size: 0, ino: (0, 0) }
}

/// Sorted lines in a part of a temporary file.
struct Run { file: Rc<In>, from: u64, to: u64, longest: usize }

/// Where the lines to merge come from, one buffer at a time.
enum From { Run(Run), File(Option<In>, &'static [u8]) }

/// `before` is the buffer before this one: the line that was given last may be in there.
pub struct Source { from: From, buf: Vec<u8>, at: usize, before: Vec<u8>, held: Held }

impl Source {
    pub fn file(name: &'static [u8]) -> Source {
        Source { from: From::File(None, name), buf: Vec::new(), at: 0, before: Vec::new(), held: Held::default() }
    }
    pub fn open(&mut self) {
        if let From::File(f @ None, name) = &mut self.from {
            *f = Some(input(name).unwrap_or_else(|e| die(2, [b"open failed: ", &quoted_if(name)[..], b": ", error_text(e).as_bytes()].concat())));
        }
    }
    fn longest(&self) -> usize {
        match &self.from { From::Run(r) => r.longest, _ => 0 }
    }
    /// Reads on; 0 at the end.
    fn more(&mut self, block: usize) -> usize {
        self.open();
        self.held.grow(self.buf.capacity() + self.before.capacity());
        match &mut self.from {
            From::File(f, name) => f.as_ref().unwrap().read(&mut self.buf, block).unwrap_or_else(|e| die(2, [b"read failed: ", &quoted_if(name)[..], b": ", error_text(e).as_bytes()].concat())),
            From::Run(r) => {
                let n = block.min((r.to - r.from) as usize);
                if n == 0 { return 0 }
                self.buf.reserve(n);
                let got = unsafe { libc::pread(r.file.fd, self.buf.as_mut_ptr().add(self.buf.len()).cast(), n, r.from as i64) };
                if got <= 0 { die(2, [b"read failed: temporary file: ", error_text(if got < 0 { errno() } else { libc::EIO }).as_bytes()].concat()) }
                unsafe { self.buf.set_len(self.buf.len() + got as usize) };
                r.from += got as u64;
                // The block after this one comes while this one is used.
                unsafe { libc::posix_fadvise(r.file.fd, r.from as i64, block.min((r.to - r.from) as usize) as i64, libc::POSIX_FADV_WILLNEED) };
                got as usize
            }
        }
    }
    /// The next line, which stays until the next call; with `keep`, so does the one before it.
    pub fn next(&mut self, end: u8, block: usize, keep: bool) -> Option<&'static [u8]> {
        let mut looked = self.at;
        let mut turned = false;
        loop {
            if let Some(p) = memchr(end, &self.buf[looked..]) {
                let l = forever(&self.buf[self.at..looked + p]);
                self.at = looked + p + 1;
                return Some(l);
            }
            if !turned {
                if keep {
                    std::mem::swap(&mut self.buf, &mut self.before);
                    self.buf.clear();
                    self.buf.extend_from_slice(&self.before[self.at..]);
                } else {
                    self.buf.drain(..self.at);
                }
                (self.at, turned) = (0, true);
            }
            looked = self.buf.len();
            if self.more(block) == 0 {
                self.at = looked;
                return (looked > 0).then(|| forever(&self.buf));
            }
        }
    }
}

/// What a sort on disk has to know besides the order.
pub struct Disk { pub end: u8, pub unique: bool, pub memory: usize, pub batch: Option<usize>, pub folder: Option<&'static [u8]>, pub sources: Vec<Source> }

impl Disk {
    /// Writes a run of the lines that `lines` gives to the function it gets.
    pub fn write(&self, file: &Rc<In>, lines: impl FnOnce(&mut dyn FnMut(&[u8]))) -> Source {
        let from = file.seek(0, libc::SEEK_END) as u64;
        let (mut buf, mut to, mut longest) = (Vec::new(), from, 0);
        let mut flush = |buf: &mut Vec<u8>, line: &[u8]| {
            if let Err(e) = write_all(file.fd, buf).and_then(|()| write_all(file.fd, line)) { die(2, [b"write failed: temporary file in ", &quoted(folder(self.folder))[..], b": ", error_text(e).as_bytes()].concat()) }
            to += (buf.len() + line.len()) as u64;
            buf.clear();
        };
        lines(&mut |l| {
            longest = longest.max(l.len());
            // Without a second copy of a long one.
            if l.len() >= BLOCK { flush(&mut buf, l) } else { buf.extend_from_slice(l) }
            buf.push(self.end);
            if buf.len() >= BLOCK { flush(&mut buf, b"") }
        });
        flush(&mut buf, b"");
        Source { from: From::Run(Run { file: file.clone(), from, to, longest }), buf: Vec::new(), at: 0, before: Vec::new(), held: Held::default() }
    }
    pub fn file(&self) -> Rc<In> {
        Rc::new(unnamed(folder(self.folder)))
    }
    /// How many of these one merge takes: each has a buffer, with -u two, which hold at least its longest line.
    fn together(&self, sources: &[Source]) -> usize {
        let mut limit = unsafe { std::mem::zeroed::<libc::rlimit>() };
        unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
        let most = self.batch.unwrap_or((self.memory / 4 / BLOCK).clamp(16, 512)).min((limit.rlim_cur as usize).saturating_sub(8)).max(2);
        let mut room = self.memory;
        sources.iter().take(most).enumerate().take_while(|(i, s)| {
            let line = s.longest() * (1 + self.unique as usize);
            let fits = line <= room;
            room = room.saturating_sub(line);
            fits || *i < 2
        }).count()
    }
    /// Merges until one more merge takes all that are left; only as many as that needs, as each time costs a whole copy on disk.
    pub fn prepare<K: Copy>(&mut self, key: &impl Fn(&'static [u8]) -> K, order: &impl Fn(&Entry<K>, &Entry<K>) -> Ordering) {
        loop {
            let n = self.sources.len();
            let most = self.together(&self.sources);
            if most >= n {
                // Two lines that don't fit side by side can't be compared: said before the result's file is touched.
                let need: usize = self.sources.iter().map(|s| s.longest() * (1 + self.unique as usize)).sum();
                if need > self.memory && need > free_memory() { exhausted() }
                return self.sources.iter_mut().for_each(Source::open);
            }
            let (mut left, mut next, file, mut over) = (std::mem::take(&mut self.sources), Vec::new(), self.file(), n - most);
            while !left.is_empty() {
                let rest = left.split_off(self.together(&left).min(over + 1));
                over -= left.len() - 1;
                next.push(if left.len() == 1 { left.pop().unwrap() } else { self.write(&file, |put| self.merge(left, key, order, put)) });
                left = rest;
            }
            self.sources = next;
        }
    }
    /// Gives all lines in order. Of equal ones the earlier source's comes first, and is the one that -u keeps.
    pub fn merge<K: Copy>(&self, mut sources: Vec<Source>, key: &impl Fn(&'static [u8]) -> K, order: &impl Fn(&Entry<K>, &Entry<K>) -> Ordering, put: &mut dyn FnMut(&[u8])) {
        let block = (self.memory / 4 / sources.len().max(1)).clamp(1 << 12, BLOCK);
        let mut heads: Vec<Entry<K>> = Vec::new();
        sources.retain_mut(|s| s.next(self.end, block, self.unique).map(|l| heads.push((key(l), l))).is_some());
        let before = |heads: &[Entry<K>], a: usize, b: usize| order(&heads[a], &heads[b]).then(a.cmp(&b)) == Less;
        // The sources in the order of their first lines.
        let mut line: Vec<usize> = (0..sources.len()).collect();
        line.sort_by(|a, b| order(&heads[*a], &heads[*b]));
        let mut last: Option<Entry<K>> = None;
        while let Some(&first) = line.first() {
            let head = heads[first];
            if !self.unique || last.is_none_or(|l| order(&l, &head) != Equal) { put(head.1) }
            last = Some(head);
            let Some(l) = sources[first].next(self.end, block, self.unique) else { line.remove(0); continue };
            heads[first] = (key(l), l);
            if line.len() > 1 && before(&heads, line[1], first) {
                let n = line[2..].partition_point(|s| before(&heads, *s, first)) + 2;
                line[..n].rotate_left(1);
            }
        }
    }
}
