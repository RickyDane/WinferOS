use std::ffi::CString;

pub type Args = Vec<&'static [u8]>;

/// "Let the GNU tool do this": only before anything was written.
#[derive(Debug)]
pub struct Gnu;
pub type Res = Result<i32, Gnu>;

pub fn var(name: &str) -> Option<&'static [u8]> {
    let name = CString::new(name).unwrap();
    let p = unsafe { libc::getenv(name.as_ptr()) };
    if p.is_null() { None } else { Some(unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes()).filter(|v| !v.is_empty()) }
}

fn plain_locale(v: &[u8]) -> Option<bool> {
    match v {
        b"C" | b"POSIX" => Some(false),
        b"C.UTF-8" | b"C.utf8" => Some(true),
        _ => None,
    }
}

/// Settings under which GNU's output looks different from what is written here.
pub fn foreign_settings() -> bool {
    var("POSIXLY_CORRECT").is_some()
        || ["LC_ALL", "LC_CTYPE", "LC_COLLATE", "LC_MESSAGES", "LC_NUMERIC", "LC_TIME", "LANG"].iter().any(|n| var(n).is_some_and(|v| plain_locale(v).is_none()))
}

pub fn utf8_locale() -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"].iter().find_map(|n| var(n)).and_then(plain_locale).unwrap_or(false)
}

pub fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

pub fn error_text(e: i32) -> String {
    unsafe { std::ffi::CStr::from_ptr(libc::strerror(e)) }.to_string_lossy().into_owned()
}

pub fn write_all(fd: i32, mut b: &[u8]) -> Result<(), i32> {
    while !b.is_empty() {
        let n = unsafe { libc::write(fd, b.as_ptr().cast(), b.len()) };
        if n < 0 {
            let e = errno();
            if e == libc::EINTR { continue }
            return Err(e);
        }
        b = &b[n as usize..];
    }
    Ok(())
}

/// Standard output, written in large pieces.
pub struct Out {
    pub buf: Vec<u8>,
    name: &'static str,
    code: i32,
    started: bool,
}

const FULL: usize = 1 << 16;

impl Out {
    pub fn new(name: &'static str, code: i32) -> Out {
        Out { buf: Vec::with_capacity(FULL + 4096), name, code, started: false }
    }
    #[inline]
    pub fn put(&mut self, b: &[u8]) {
        if self.buf.len() + b.len() > FULL {
            self.flush();
            if b.len() >= FULL { return self.direct(b) }
        }
        self.buf.extend_from_slice(b);
    }
    #[inline]
    pub fn byte(&mut self, b: u8) {
        self.put(&[b]);
    }
    pub fn direct(&mut self, b: &[u8]) {
        self.started = true;
        if let Err(e) = write_all(1, b) {
            let _ = write_all(2, format!("{}: write error: {}\n", self.name, error_text(e)).as_bytes());
            unsafe { libc::_exit(self.code) }
        }
    }
    pub fn flush(&mut self) {
        if !self.buf.is_empty() {
            let b = std::mem::take(&mut self.buf);
            self.direct(&b);
            self.buf = b;
            self.buf.clear();
        }
    }
    /// Whether nothing left this process yet.
    pub fn untouched(&self) -> bool {
        !self.started
    }
}

pub fn number(out: &mut Vec<u8>, n: u64, width: usize) {
    let mut d = [b' '; 40];
    let (mut i, mut n) = (d.len(), n);
    loop {
        i -= 1;
        d[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 { break }
    }
    let start = i.min(d.len() - width.min(d.len()));
    out.extend_from_slice(&d[start..]);
}

pub fn digits(n: u64) -> usize {
    n.checked_ilog10().unwrap_or(0) as usize + 1
}

/// A plain decimal number, nothing around it.
pub fn parse(b: &[u8]) -> Result<u64, Gnu> {
    if b.is_empty() || b.len() > 18 || !b.iter().all(u8::is_ascii_digit) { return Err(Gnu) }
    Ok(b.iter().fold(0, |n, d| n * 10 + (d - b'0') as u64))
}

pub struct In {
    pub fd: i32,
    pub name: &'static [u8],
    pub regular: bool,
    pub size: u64,
    pub ino: (u64, u64),
}

pub fn stat_of(fd: i32) -> Result<libc::stat, i32> {
    let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::fstat(fd, &mut st) } < 0 { Err(errno()) } else { Ok(st) }
}

pub fn is(st: &libc::stat, kind: libc::mode_t) -> bool {
    st.st_mode & libc::S_IFMT == kind
}

pub fn open(name: &[u8]) -> Result<i32, i32> {
    let path = CString::new(name).map_err(|_| libc::EINVAL)?;
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) };
    if fd < 0 { Err(errno()) } else { Ok(fd) }
}

/// Opens every input first: if one is missing or a folder, GNU does it all and words the error.
pub fn open_all(names: &[&'static [u8]]) -> Result<Vec<In>, Gnu> {
    if names.len() > 500 { return Err(Gnu) }
    let names = if names.is_empty() { &[&b"-"[..]][..] } else { names };
    if names.iter().filter(|n| **n == b"-").count() > 1 { return Err(Gnu) }
    names.iter().map(|&name| {
        let fd = if name == b"-" { 0 } else { open(name).map_err(|_| Gnu)? };
        let st = stat_of(fd).map_err(|_| Gnu)?;
        if is(&st, libc::S_IFDIR) { return Err(Gnu) }
        Ok(In { fd, name, regular: is(&st, libc::S_IFREG), size: st.st_size as u64, ino: (st.st_dev as u64, st.st_ino as u64) })
    }).collect()
}

impl In {
    /// Reads once into the free end of `buf`, at most `max` bytes. 0 is the end.
    pub fn read(&self, buf: &mut Vec<u8>, max: usize) -> usize {
        buf.reserve(max);
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().add(buf.len()).cast(), max) };
            if n >= 0 {
                unsafe { buf.set_len(buf.len() + n as usize) };
                return n as usize;
            }
            if errno() != libc::EINTR {
                let name = if self.name == b"-" { b"standard input" } else { self.name };
                let _ = write_all(2, &[b"error reading '", name, b"': ", error_text(errno()).as_bytes(), b"\n"].concat());
                unsafe { libc::_exit(1) }
            }
        }
    }
    pub fn read_all(&self, buf: &mut Vec<u8>) {
        let mut step = if self.regular { self.size as usize + 1 } else { 1 << 16 }.clamp(4096, 1 << 26);
        while self.read(buf, step) > 0 { step = step.clamp(1 << 16, 1 << 20) }
    }
    pub fn seek(&self, by: i64, whence: i32) -> i64 {
        unsafe { libc::lseek(self.fd, by, whence) }
    }
}

/// Lets the GNU tool work although standard input was read already: it gets those bytes and the rest through a pipe.
pub fn refeed(read: &[u8]) -> Gnu {
    let mut p = [0i32; 2];
    unsafe {
        if libc::pipe(p.as_mut_ptr()) < 0 { libc::_exit(2) }
        match libc::fork() {
            -1 => libc::_exit(2),
            0 => {
                libc::close(p[0]);
                // A child of its own that nobody waits for, so the GNU tool never sees one it didn't start.
                if write_all(p[1], read).is_ok() {
                    let mut b = vec![0u8; 1 << 16];
                    loop {
                        let n = libc::read(0, b.as_mut_ptr().cast(), b.len());
                        if n <= 0 || write_all(p[1], &b[..n as usize]).is_err() { break }
                    }
                }
                libc::_exit(0)
            }
            _ => {
                libc::dup2(p[0], 0);
                libc::close(p[0]);
                libc::close(p[1]);
            }
        }
    }
    Gnu
}

/// The first byte from 128 on, from `at` on.
pub fn non_ascii(b: &[u8], at: usize) -> Option<usize> {
    let mut i = at;
    for c in b[at..].chunks(64) {
        if c.iter().fold(0, |a, x| a | x) & 0x80 != 0 { return Some(i + c.iter().position(|x| *x >= 0x80).unwrap()) }
        i += c.len();
    }
    None
}
