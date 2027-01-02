use std::ffi::{CStr, CString};
use std::sync::OnceLock;

pub type Args = Vec<&'static [u8]>;

static PROG: OnceLock<&'static [u8]> = OnceLock::new();

pub fn set_prog(p: &'static [u8]) {
    let _ = PROG.set(p);
}

/// The name this was called by, as GNU's tools put it in front of their messages.
pub fn prog() -> &'static [u8] {
    PROG.get().copied().unwrap_or(b"?")
}

pub fn base(p: &[u8]) -> &[u8] {
    &p[p.iter().rposition(|b| *b == b'/').map_or(0, |i| i + 1)..]
}

pub fn exit(code: i32) -> ! {
    unsafe { libc::_exit(code) }
}

pub fn say(b: &[u8]) {
    let _ = write_all(2, b);
}

/// `name: what` on standard error.
pub fn warn(what: impl AsRef<[u8]>) {
    say(&[prog(), b": ", what.as_ref(), b"\n"].concat());
}

pub fn die(code: i32, what: impl AsRef<[u8]>) -> ! {
    warn(what);
    exit(code)
}

pub fn var(name: &str) -> Option<&'static [u8]> {
    let name = CString::new(name).unwrap();
    let p = unsafe { libc::getenv(name.as_ptr()) };
    if p.is_null() { None } else { Some(unsafe { CStr::from_ptr(p) }.to_bytes()).filter(|v| !v.is_empty()) }
}

/// Whether the system has a locale of this name.
pub fn installed(v: &[u8]) -> bool {
    let low = v.to_ascii_lowercase();
    if matches!(v, b"C" | b"POSIX") || matches!(&low[..], b"c.utf-8" | b"c.utf8") { return true }
    // The archive has the names in this form.
    let name = if low.ends_with(b".utf-8") { [&v[..v.len() - 6], b".utf8"].concat() } else if low.ends_with(b".utf8") { [&v[..v.len() - 5], b".utf8"].concat() } else { v.to_vec() };
    std::fs::read("/usr/lib/locale/locale-archive").is_ok_and(|a| memchr::memmem::find(&a, &name).is_some())
        || std::fs::metadata(format!("/usr/lib/locale/{}", String::from_utf8_lossy(&name))).is_ok()
}

/// Whether text is UTF-8. A locale that isn't installed counts as "C", as everywhere.
pub fn utf8_locale() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| {
        let Some(v) = ["LC_ALL", "LC_CTYPE", "LANG"].iter().find_map(|n| var(n)) else { return false };
        let low = v.to_ascii_lowercase();
        (low.ends_with(b".utf-8") || low.ends_with(b".utf8")) && installed(v)
    })
}

pub fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// glibc's wording where musl's is another one.
pub fn error_text(e: i32) -> String {
    match e {
        libc::EBADF => "Bad file descriptor".into(),
        libc::EIO => "Input/output error".into(),
        libc::ELOOP => "Too many levels of symbolic links".into(),
        libc::ENAMETOOLONG => "File name too long".into(),
        libc::ENXIO => "No such device or address".into(),
        libc::ETXTBSY => "Text file busy".into(),
        libc::EMFILE => "Too many open files".into(),
        libc::ENOTEMPTY => "Directory not empty".into(),
        libc::EXDEV => "Invalid cross-device link".into(),
        libc::EINVAL => "Invalid argument".into(),
        libc::EOVERFLOW => "Value too large for defined data type".into(),
        libc::ESRCH => "No such process".into(),
        libc::ENOMEM => "Cannot allocate memory".into(),
        libc::EOPNOTSUPP => "Operation not supported".into(),
        e => unsafe { CStr::from_ptr(libc::strerror(e)) }.to_string_lossy().into_owned(),
    }
}

/// A word in the quotes of the locale: 'x' or ‘x’.
pub fn quote(b: &[u8]) -> Vec<u8> {
    let (a, z) = if utf8_locale() { ("‘", "’") } else { ("'", "'") };
    let mut v = a.as_bytes().to_vec();
    escape(b, &mut v, if utf8_locale() { None } else { Some(b'\'') });
    v.extend(z.as_bytes());
    v
}

/// Control characters and broken text as in C.
pub fn escape(b: &[u8], v: &mut Vec<u8>, also: Option<u8>) {
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let n = char_len(b, i);
        if n > 1 { v.extend(&b[i..i + n]); i += n; continue }
        i += 1;
        match c {
            7 => v.extend(b"\\a"), 8 => v.extend(b"\\b"), 9 => v.extend(b"\\t"), 10 => v.extend(b"\\n"),
            11 => v.extend(b"\\v"), 12 => v.extend(b"\\f"), 13 => v.extend(b"\\r"), b'\\' => v.extend(b"\\\\"),
            c if Some(c) == also => v.extend([b'\\', c]),
            0x20..=0x7e => v.push(c),
            c => v.extend(format!("\\{c:03o}").as_bytes()),
        }
    }
}

/// Bytes of the character at `i`; 1 for broken text and outside of UTF-8.
pub fn char_len(b: &[u8], i: usize) -> usize {
    if b[i] < 0xc2 || !utf8_locale() { return 1 }
    let n = match b[i] { 0xc2..=0xdf => 2, 0xe0..=0xef => 3, 0xf0..=0xf4 => 4, _ => return 1 };
    if b.get(i..i + n).is_some_and(|c| std::str::from_utf8(c).is_ok()) { n } else { 1 }
}

/// A name as one would type it in a shell; `always`: in quotes even if it needs none.
pub fn shell_quote(b: &[u8], always: bool) -> Vec<u8> {
    let odd = |b: &[u8], i: usize| b[i] < 0x20 || b[i] == 0x7f || (b[i] >= 0x80 && char_len(b, i) == 1);
    let (mut i, mut strange, mut special) = (0, false, b.is_empty());
    while i < b.len() {
        strange |= odd(b, i);
        special |= match b[i] {
            b' ' | b'"' | b'\'' | b'$' | b'&' | b'(' | b')' | b'*' | b';' | b'<' | b'>' | b'[' | b'\\' | b'^' | b'`' | b'|' | b'?' | b'!' | b'=' => true,
            b'#' | b'~' => i == 0,
            b'{' | b'}' => b.len() == 1,
            _ => false,
        };
        i += char_len(b, i);
    }
    if !strange && !special && !always { return b.to_vec() }
    if !strange && b.contains(&b'\'') && !b.iter().any(|c| matches!(c, b'"' | b'$' | b'`' | b'\\' | b'!')) { return [b"\"", b, b"\""].concat() }
    let (mut v, mut inside, mut i) = (vec![b'\''], true, 0);
    // $'..' around what can't be shown.
    let mut dollar = false;
    while i < b.len() {
        let n = char_len(b, i);
        if odd(b, i) {
            if !dollar { v.extend(b"'$'"); dollar = true }
            escape(&b[i..i + 1], &mut v, None);
            inside = true;
        } else {
            if dollar { v.extend(b"''"); dollar = false }
            if b[i] == b'\'' { v.extend(b"'\\''") } else { v.extend(&b[i..i + n]) }
        }
        i += n;
    }
    if inside { v.push(b'\'') }
    v
}

pub fn quoted(b: &[u8]) -> Vec<u8> {
    shell_quote(b, true)
}

pub fn quoted_if(b: &[u8]) -> Vec<u8> {
    // Colons would look like the message's own.
    shell_quote(b, b.contains(&b':'))
}

pub fn write_all(fd: i32, mut b: &[u8]) -> Result<(), i32> {
    while !b.is_empty() {
        let n = unsafe { libc::write(fd, b.as_ptr().cast(), b.len()) };
        if n < 0 {
            let e = errno();
            if e == libc::EINTR { continue }
            if e == libc::EAGAIN {
                let mut p = libc::pollfd { fd, events: libc::POLLOUT, revents: 0 };
                unsafe { libc::poll(&mut p, 1, -1) };
                continue;
            }
            return Err(e);
        }
        b = &b[n as usize..];
    }
    Ok(())
}

/// Standard output or another file, written in large pieces.
pub struct Out {
    pub buf: Vec<u8>,
    pub fd: i32,
    /// The exit code if it can't be written.
    code: i32,
    /// `stdbuf -oL` and `-o0`: nothing waits here longer than to the end of its line.
    eager: bool,
}

const FULL: usize = 1 << 16;

impl Out {
    pub fn new(code: i32) -> Out {
        Out::to(1, code)
    }
    pub fn to(fd: i32, code: i32) -> Out {
        Out { buf: Vec::with_capacity(FULL + 4096), fd, code, eager: fd == 1 && matches!(var("_STDBUF_O"), Some(b"L" | b"0")) }
    }
    #[inline]
    pub fn put(&mut self, b: &[u8]) {
        if self.buf.len() + b.len() > FULL {
            self.flush();
            if b.len() >= FULL { return self.direct(b) }
        }
        self.buf.extend_from_slice(b);
        if self.eager && b.last() == Some(&b'\n') { self.flush() }
    }
    #[inline]
    pub fn byte(&mut self, b: u8) {
        self.put(&[b]);
    }
    pub fn direct(&mut self, b: &[u8]) {
        if let Err(e) = write_all(self.fd, b) {
            let t = error_text(e);
            match base(prog()) {
                b"head" => warn(format!("error writing 'standard output': {t}")),
                b"tail" => warn(format!("error writing 'standard output': {t}")),
                b"sort" => warn(format!("write failed: 'standard output': {t}")),
                b"sed" => warn(format!("couldn't write {} items to stdout: {t}", b.len())),
                b"find" => warn(format!("write error: {t}")),
                _ => warn(format!("write error: {t}")),
            }
            exit(self.code)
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
    /// A message at this place in the output.
    pub fn warn(&mut self, what: impl AsRef<[u8]>) {
        self.flush();
        warn(what);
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
    if width > d.len() { out.resize(out.len() + width - d.len(), b' ') }
    let start = i.min(d.len() - width.min(d.len()));
    out.extend_from_slice(&d[start..]);
}

pub fn digits(n: u64) -> usize {
    n.checked_ilog10().unwrap_or(0) as usize + 1
}

/// A plain decimal number, nothing around it; what is too large becomes the largest.
pub fn parse(b: &[u8]) -> Option<u64> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) { return None }
    Some(b.iter().fold(0u64, |n, d| n.saturating_mul(10).saturating_add((d - b'0') as u64)))
}

/// With a sign.
pub fn parse_signed(b: &[u8]) -> Option<i64> {
    let (neg, d) = match b.first() { Some(b'-') => (true, &b[1..]), Some(b'+') => (false, &b[1..]), _ => (false, b) };
    let n = parse(d)?.min(i64::MAX as u64) as i64;
    Some(if neg { -n } else { n })
}

pub struct In {
    pub fd: i32,
    pub regular: bool,
    pub dir: bool,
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

pub fn cstr(name: &[u8]) -> CString {
    CString::new(&name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())]).unwrap()
}

pub fn open(name: &[u8]) -> Result<i32, i32> {
    let fd = unsafe { libc::open(cstr(name).as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) };
    if fd < 0 { Err(errno()) } else { Ok(fd) }
}

pub fn create(name: &[u8]) -> Result<i32, i32> {
    let fd = unsafe { libc::open(cstr(name).as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC, 0o666) };
    if fd < 0 { Err(errno()) } else { Ok(fd) }
}

/// Opens a file; `-` is standard input.
pub fn input(name: &'static [u8]) -> Result<In, i32> {
    file_of(if name == b"-" { 0 } else { open(name)? })
}

/// The same without waiting for the other end of a named pipe.
pub fn input_at_once(name: &'static [u8]) -> Result<In, i32> {
    if name == b"-" { return file_of(0) }
    let fd = unsafe { libc::open(cstr(name).as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NONBLOCK) };
    if fd < 0 { Err(errno()) } else { file_of(fd) }
}

fn file_of(fd: i32) -> Result<In, i32> {
    let st = stat_of(fd)?;
    Ok(In { fd, regular: is(&st, libc::S_IFREG), dir: is(&st, libc::S_IFDIR), size: st.st_size as u64, ino: (st.st_dev as u64, st.st_ino as u64) })
}

/// Standard output, if it is a file.
pub fn output_file() -> Option<(u64, u64)> {
    stat_of(1).ok().filter(|s| is(s, libc::S_IFREG)).map(|s| (s.st_dev as u64, s.st_ino as u64))
}

impl In {
    /// Reads once into the free end of `buf`, at most `max` bytes. 0 is the end.
    pub fn read(&self, buf: &mut Vec<u8>, max: usize) -> Result<usize, i32> {
        // Twice as much each time could be more than there is, and the system has no work with moving large ones.
        if buf.len() < 1 << 26 { buf.reserve(max) } else if buf.capacity() - buf.len() < max { buf.reserve_exact(max.max(buf.len() / 8)) }
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().add(buf.len()).cast(), max) };
            if n >= 0 {
                unsafe { buf.set_len(buf.len() + n as usize) };
                return Ok(n as usize);
            }
            if errno() != libc::EINTR { return Err(errno()) }
        }
    }
    pub fn read_all(&self, buf: &mut Vec<u8>) -> Result<(), i32> {
        let mut step = if self.regular { self.size as usize + 1 } else { 1 << 16 }.clamp(4096, 1 << 26);
        while self.read(buf, step)? > 0 { step = step.clamp(1 << 16, 1 << 20) }
        Ok(())
    }
    pub fn seek(&self, by: i64, whence: i32) -> i64 {
        unsafe { libc::lseek(self.fd, by, whence) }
    }
}

impl Drop for In {
    fn drop(&mut self) {
        if self.fd > 2 { unsafe { libc::close(self.fd) }; }
    }
}

/// The names in a file, separated by zero bytes (`--files0-from`).
pub fn names_from(v: &'static [u8], code: i32) -> Vec<&'static [u8]> {
    let mut b = Vec::new();
    match input(v).and_then(|f| f.read_all(&mut b)) {
        Ok(()) => {}
        Err(e) => die(code, [b"cannot open ", &quoted(v)[..], b" for reading: ", error_text(e).as_bytes()].concat()),
    }
    let b: &'static [u8] = b.leak();
    b.strip_suffix(b"\0").unwrap_or(b).split(|c| *c == 0).filter(|n| !n.is_empty()).collect()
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

pub fn now() -> (i64, i64) {
    let mut t = unsafe { std::mem::zeroed::<libc::timespec>() };
    unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut t) };
    (t.tv_sec as i64, t.tv_nsec as i64)
}

pub fn local_time(t: i64) -> libc::tm {
    let mut tm = unsafe { std::mem::zeroed::<libc::tm>() };
    unsafe { libc::localtime_r(&(t as _), &mut tm) };
    tm
}

pub fn strftime(format: &CStr, tm: &libc::tm) -> Vec<u8> {
    let mut b = vec![0u8; 512];
    let n = unsafe { libc::strftime(b.as_mut_ptr().cast(), b.len(), format.as_ptr(), tm) };
    b.truncate(n);
    b
}

/// Hidden files first, and `.` and `..` in front of them.
fn class(s: &[u8]) -> u8 {
    match s { b"" => 0, b"." => 1, b".." => 2, _ if s[0] == b'.' => 3, _ => 4 }
}

/// Without endings like .tar.gz, which count only if the rest is the same.
fn stem(s: &[u8]) -> &[u8] {
    let (mut end, mut i) = (s.len(), s.len());
    loop {
        let mut k = i;
        while k > 0 && (s[k - 1].is_ascii_alphanumeric() || s[k - 1] == b'~') { k -= 1 }
        if k == i || k < 2 || s[k - 1] != b'.' || !(s[k].is_ascii_alphabetic() || s[k] == b'~') { return &s[..end] }
        i = k - 1;
        end = i;
    }
}

/// Compares names with numbers in them by their value (gnulib's filevercmp).
pub fn version_order(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let (ca, cb) = (class(a), class(b));
    if ca != cb { return ca.cmp(&cb) }
    if ca < 3 { return Equal }
    let (sa, sb) = (stem(a), stem(b));
    let r = verrev(sa, sb);
    if r != Equal || (sa.len() == a.len() && sb.len() == b.len()) { return r }
    verrev(a, b)
}

/// A number that is smaller if `version_order` finds the name less; equal ones say nothing. Each character that isn't a digit takes 10
/// bits, a number these, too, then how many digits it has and the digits. The end is like a 0.
pub fn version_start(s: &[u8]) -> u64 {
    let c = class(s);
    let (mut v, mut room) = ((c as u64) << 61, 61);
    if c < 3 { return v }
    let mut s = stem(s);
    loop {
        let (n, bits, used) = match s.first() {
            Some(c) if c.is_ascii_alphabetic() => (*c as u64 + 2, 10, 1),
            Some(b'~') => (0, 10, 1),
            Some(c) if !c.is_ascii_digit() => (*c as u64 + 258, 10, 1),
            _ => {
                let zeros = s.iter().take_while(|c| **c == b'0').count();
                let digits = s[zeros..].iter().take_while(|c| c.is_ascii_digit()).count();
                // With more than 10 digits, it ends here.
                let (size, seen) = (digits.min(11), if digits > 10 { 0 } else { digits });
                let n = s[zeros..zeros + seen].iter().fold(2 << 4 | size as u64, |n, c| n << 4 | (c - b'0') as u64);
                (n, 14 + 4 * seen as u32, if digits > 10 { usize::MAX } else { zeros + digits })
            }
        };
        if bits > room { return v | n >> (bits - room) }
        room -= bits;
        v |= n << room;
        if used > s.len() { return v }
        s = &s[used..];
    }
}

fn verrev(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let order = |s: &[u8], i: usize| -> i32 {
        match s.get(i) {
            None => -1,
            Some(c) if c.is_ascii_digit() => 0,
            Some(c) if c.is_ascii_alphabetic() => *c as i32,
            Some(b'~') => -2,
            Some(c) => *c as i32 + 256,
        }
    };
    let digit = |s: &[u8], i: usize| s.get(i).is_some_and(u8::is_ascii_digit);
    let (mut i, mut k) = (0, 0);
    while i < a.len() || k < b.len() {
        while (i < a.len() && !digit(a, i)) || (k < b.len() && !digit(b, k)) {
            let (x, y) = (order(a, i), order(b, k));
            if x != y { return x.cmp(&y) }
            i += 1;
            k += 1;
        }
        while a.get(i) == Some(&b'0') { i += 1 }
        while b.get(k) == Some(&b'0') { k += 1 }
        let mut first = Equal;
        while digit(a, i) && digit(b, k) {
            if first == Equal { first = a[i].cmp(&b[k]) }
            i += 1;
            k += 1;
        }
        if digit(a, i) { return Greater }
        if digit(b, k) { return Less }
        if first != Equal { return first }
    }
    Equal
}
