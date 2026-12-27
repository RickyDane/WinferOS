use crate::opts::{self, L};
use crate::util::*;
use crate::walk::{self, Glob, join};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::os::unix::ffi::{OsStrExt, OsStringExt};

struct File {
    name: Vec<u8>,
    path: Vec<u8>,
    kind: u8,
    st: Option<libc::stat>,
    /// Where a link leads to, and the kind of that (none if there's nothing).
    link: Vec<u8>,
    to: Option<libc::stat>,
    /// `+` for access lists, `.` for a security context.
    mark: u8,
    born: Option<(i64, i64)>,
    /// It was looked at, but in vain.
    lost: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Format { Long, One, Columns, Across, Commas }
#[derive(Clone, Copy, PartialEq)]
enum Sort { Name, None, Size, Time, Version, Extension, Width }
#[derive(Clone, Copy, PartialEq)]
enum Style { Literal, Locale, Shell, ShellAlways, ShellEscape, ShellEscapeAlways, C, CMaybe, Escape }
#[derive(Clone, Copy, PartialEq)]
enum Time { Modified, Changed, Used, Born }
#[derive(Clone, Copy, PartialEq)]
enum Follow { No, Folders, Given, All }

#[derive(Clone, Copy)]
enum Unit { Size(u64), Human(u64) }

struct Set {
    format: Format, sort: Sort, reverse: bool, time: Time, style: Style, hide_control: bool, follow: Follow,
    all: u8, dirs: bool, folders_first: bool, inode: bool, blocks: bool, deep: bool, owner: bool, group: bool, author: bool, numeric: bool, context: bool,
    /// 0 none, 1 only `/`, 2 file types, 3 all.
    mark: u8,
    blocks_in: Unit, sizes_in: Unit, unit_text: String,
    width: usize, tab: usize, colors: Option<Colors>, links: bool, eol: u8, when: (Vec<u8>, Vec<u8>), hide: Vec<Glob>, ignore: Vec<Glob>, now: (i64, i64),
    dired: Option<RefCell<Places>>,
}

/// For `--dired`: where names and folders stand in the output, and how much of it came before the text at hand.
#[derive(Default)]
struct Places { names: Vec<usize>, folders: Vec<usize>, before: usize }

/// LS_COLORS: what kinds of files look like, and endings (with whether capital letters matter).
struct Colors { kinds: HashMap<[u8; 2], Vec<u8>>, ends: Vec<(Vec<u8>, Vec<u8>, bool)>, used: Cell<bool>, bytes: Cell<usize> }

impl Colors {
    fn new() -> Colors {
        let mut kinds: HashMap<[u8; 2], Vec<u8>> = [("lc", "\x1b["), ("rc", "m"), ("rs", "0"), ("di", "01;34"), ("ln", "01;36"), ("pi", "33"), ("so", "01;35"), ("bd", "01;33"), ("cd", "01;33"),
            ("ex", "01;32"), ("do", "01;35"), ("su", "37;41"), ("sg", "30;43"), ("st", "37;44"), ("ow", "34;42"), ("tw", "30;42")]
            .iter().map(|(k, v)| (k.as_bytes().try_into().unwrap(), v.as_bytes().to_vec())).collect();
        let mut ends = Vec::new();
        for p in var("LS_COLORS").unwrap_or(b"").split(|b| *b == b':') {
            let Some(e) = p.iter().rposition(|b| *b == b'=') else { continue };
            let (k, v) = (&p[..e], &p[e + 1..]);
            if let Some(end) = k.strip_prefix(b"*") { ends.push((end.to_vec(), v.to_vec(), false)) } else if let Ok(k) = k.try_into() { kinds.insert(k, v.to_vec()); }
        }
        // The last one counts. Two that differ in capital letters only, and in their colours, are taken as they are.
        ends.reverse();
        let mut gone = vec![false; ends.len()];
        for i in 0..ends.len() {
            let mut same = false;
            for k in i + 1..ends.len() {
                if gone[k] || !ends[i].0.eq_ignore_ascii_case(&ends[k].0) { continue }
                if ends[i].0 == ends[k].0 || same { gone[k] = true } else if ends[i].1 == ends[k].1 { gone[k] = true; same = true } else { ends[i].2 = true; ends[k].2 = true }
            }
        }
        let mut gone = gone.into_iter();
        ends.retain(|_| !gone.next().unwrap());
        Colors { kinds, ends, used: Cell::new(false), bytes: Cell::new(0) }
    }
    /// Links look like what they lead to.
    fn through(&self) -> bool {
        self.kinds[b"ln"] == b"target"
    }
    fn kind(&self, k: &[u8; 2]) -> Option<&[u8]> {
        self.kinds.get(k).map(|v| &v[..]).filter(|v| !matches!(*v, b"" | b"0" | b"00"))
    }
    fn of(&self, name: &[u8], kind: u8, st: Option<&libc::stat>, broken: bool, target: bool) -> Option<&[u8]> {
        let mode = st.map_or(0, |s| s.st_mode);
        let own = match kind {
            libc::DT_REG => {
                if mode & libc::S_ISUID != 0 && self.kind(b"su").is_some() { b"su" } else if mode & libc::S_ISGID != 0 && self.kind(b"sg").is_some() { b"sg" }
                else if mode & 0o111 != 0 && self.kind(b"ex").is_some() { b"ex" } else if st.is_some_and(|s| s.st_nlink > 1) && self.kind(b"mh").is_some() { b"mh" } else { b"fi" }
            }
            libc::DT_DIR => {
                if mode & libc::S_ISVTX != 0 && mode & 0o002 != 0 && self.kind(b"tw").is_some() { b"tw" } else if mode & 0o002 != 0 && self.kind(b"ow").is_some() { b"ow" }
                else if mode & libc::S_ISVTX != 0 && self.kind(b"st").is_some() { b"st" } else { b"di" }
            }
            libc::DT_LNK => if broken && (self.through() || self.kind(b"or").is_some()) { b"or" } else { b"ln" },
            libc::DT_FIFO => b"pi", libc::DT_SOCK => b"so", libc::DT_BLK => b"bd", libc::DT_CHR => b"cd", _ => if target && self.kind(b"mi").is_some() { b"mi" } else { b"or" },
        };
        if own == b"fi" {
            let fits = |e: &[u8], exact: bool| name.len() >= e.len() && if exact { name.ends_with(e) } else { name[name.len() - e.len()..].eq_ignore_ascii_case(e) };
            if let Some((_, v, _)) = self.ends.iter().find(|(e, _, exact)| fits(e, *exact)) { return Some(v) }
        }
        self.kinds.get(own).map(|v| &v[..])
    }
    /// A code for the terminal; it doesn't count for `--dired`.
    fn code(&self, t: &[u8], out: &mut Vec<u8>) {
        // Once at the start: whatever was on before goes off.
        if !self.used.replace(true) { self.end(out) }
        out.extend_from_slice(t);
        self.bytes.set(self.bytes.get() + t.len());
    }
    fn end(&self, out: &mut Vec<u8>) {
        match self.kinds.get(b"ec") { Some(e) => self.code(e, out), None => self.code(&[&self.kinds[b"lc"][..], &self.kinds[b"rs"], &self.kinds[b"rc"]].concat(), out) }
    }
    fn start(&self, c: &[u8], out: &mut Vec<u8>) {
        self.code(&[&self.kinds[b"lc"][..], c, &self.kinds[b"rc"]].concat(), out)
    }
    /// The colour of text that has none of its own.
    fn normal(&self, out: &mut Vec<u8>) {
        if let Some(c) = self.kind(b"no") { self.start(c, out) }
    }
    /// `wraps`: the text may go on in the next line of the screen, so the rest of that is cleared.
    fn put(&self, c: Option<&[u8]>, t: &[u8], wraps: bool, out: &mut Vec<u8>) {
        let normal = self.kind(b"no").is_some();
        if let Some(c) = c {
            if normal { self.start(b"", out) }
            self.start(c, out);
        }
        out.extend_from_slice(t);
        if c.is_some() || normal {
            self.end(out);
            if wraps { self.code(self.kinds.get(b"cl").map_or(b"\x1b[K", |c| c), out) }
        }
    }
}

fn human(n: u64, base: u64) -> String {
    if n < base { return n.to_string() }
    let (mut unit, mut k) = (base, 0);
    while k < 7 && n >= unit.saturating_mul(base) { unit *= base; k += 1 }
    let mut tenths = (n as u128 * 10).div_ceil(unit as u128) as u64;
    if tenths > 100 { tenths = n.div_ceil(unit) * 10 }
    if tenths >= base * 10 && k < 7 { tenths = 10; k += 1 }
    let u = if base == 1000 { b"kMGTPEZY"[k] } else { b"KMGTPEZY"[k] } as char;
    if tenths < 100 { format!("{}.{}{u}", tenths / 10, tenths % 10) } else { format!("{}{u}", tenths / 10) }
}

impl Set {
    fn count(&self, n: u64, u: Unit) -> String {
        match u { Unit::Human(b) => human(n, b), Unit::Size(1) => n.to_string(), Unit::Size(b) => format!("{}{}", n.div_ceil(b), self.unit_text) }
    }
}

/// The units as in `--block-size`: how much one is, and what stands behind the number.
fn unit(v: &[u8]) -> Option<(Unit, String)> {
    if v.starts_with(b"human") { return Some((Unit::Human(1024), String::new())) }
    if v == b"si" { return Some((Unit::Human(1000), String::new())) }
    let v = v.strip_prefix(b"'").unwrap_or(v);
    let n = opts::size(v).filter(|n| *n > 0)?;
    let text = if v[0].is_ascii_digit() { String::new() } else { let t = String::from_utf8_lossy(v).into_owned(); if t.ends_with("iB") { t.trim_end_matches("iB").to_string() } else { t } };
    Some((Unit::Size(n), if text == "KB" { "kB".into() } else { text }))
}

pub fn mode(m: libc::mode_t) -> [u8; 10] {
    let mut s = *b"----------";
    s[0] = match m & libc::S_IFMT { libc::S_IFDIR => b'd', libc::S_IFLNK => b'l', libc::S_IFIFO => b'p', libc::S_IFSOCK => b's', libc::S_IFCHR => b'c', libc::S_IFBLK => b'b', _ => b'-' };
    for i in 0..9 { if m & (0o400 >> i) != 0 { s[i + 1] = b"rwx"[i % 3] } }
    for (bit, at, c) in [(libc::S_ISUID, 3, b's'), (libc::S_ISGID, 6, b's'), (libc::S_ISVTX, 9, b't')] {
        if m & bit != 0 { s[at] = if s[at] == b'x' { c } else { c.to_ascii_uppercase() } }
    }
    s
}

/// Names of users and groups: from /etc, else what the system's other sources say.
#[derive(Default)]
pub struct Names { users: HashMap<u32, Option<Vec<u8>>>, groups: HashMap<u32, Option<Vec<u8>>> }

impl Names {
    fn get(map: &mut HashMap<u32, Option<Vec<u8>>>, kind: &str, id: u32) -> Option<Vec<u8>> {
        if map.is_empty() {
            for l in std::fs::read(format!("/etc/{kind}")).unwrap_or_default().split(|b| *b == b'\n') {
                let mut f = l.split(|b| *b == b':');
                if let (Some(n), Some(_), Some(Some(i))) = (f.next(), f.next(), f.next().map(parse)) { map.entry(i as u32).or_insert(Some(n.to_vec())); }
            }
        }
        map.entry(id).or_insert_with(|| {
            // A static program can't load the modules that ask elsewhere; getent can.
            let more = std::fs::read("/etc/nsswitch.conf").is_ok_and(|t| t.split(|b| *b == b'\n').any(|l| l.starts_with(kind.as_bytes()) && l.split(|b| !b.is_ascii_alphanumeric()).skip(1).any(|w| !matches!(w, b"" | b"files" | b"compat" | b"systemd"))));
            if !more { return None }
            let o = std::process::Command::new("getent").args([kind, &id.to_string()]).stderr(std::process::Stdio::null()).output().ok()?;
            o.stdout.split(|b| *b == b':').next().filter(|n| !n.is_empty()).map(<[u8]>::to_vec)
        }).clone()
    }
    pub fn user(&mut self, id: u32) -> Option<Vec<u8>> { Self::get(&mut self.users, "passwd", id) }
    pub fn group(&mut self, id: u32) -> Option<Vec<u8>> { Self::get(&mut self.groups, "group", id) }
}

/// Terminals that `dircolors` knows to have colours; without LS_COLORS only those get some.
fn known_terminal() -> bool {
    if var("COLORTERM").is_some() { return true }
    let t = cstr(var("TERM").unwrap_or(b""));
    [c"Eterm", c"ansi", c"*color*", c"con[0-9]*x[0-9]*", c"cons25", c"console", c"cygwin", c"*direct*", c"dtterm", c"gnome", c"hurd", c"jfbterm", c"konsole", c"kterm", c"linux", c"linux-c", c"mlterm", c"putty",
        c"rxvt*", c"screen*", c"st", c"terminator", c"tmux*", c"vt100", c"vt220", c"xterm*"].iter().any(|p| unsafe { libc::fnmatch(p.as_ptr(), t.as_ptr(), 0) } == 0)
}

/// The full path without links in it, also if there's nothing at its end.
fn full_path(p: &[u8]) -> Vec<u8> {
    let mut at = if p.starts_with(b"/") { Vec::new() } else { std::env::current_dir().map(|d| d.into_os_string().into_vec()).unwrap_or_default() };
    if at == b"/" { at.clear() }
    let mut parts: Vec<Vec<u8>> = p.split(|b| *b == b'/').rev().map(<[u8]>::to_vec).collect();
    let mut links = 0;
    while let Some(part) = parts.pop() {
        match &part[..] {
            b"" | b"." => {}
            b".." => at.truncate(at.iter().rposition(|b| *b == b'/').unwrap_or(0)),
            name => {
                let next = [&at[..], b"/", name].concat();
                match std::fs::read_link(std::ffi::OsStr::from_bytes(&next)) {
                    Ok(l) if links < 40 => {
                        links += 1;
                        let l = l.into_os_string().into_vec();
                        if l.starts_with(b"/") { at.clear() }
                        parts.extend(l.split(|b| *b == b'/').rev().map(<[u8]>::to_vec));
                    }
                    _ => at = next,
                }
            }
        }
    }
    if at.is_empty() { b"/".to_vec() } else { at }
}

/// `t` as a link to a file (`--hyperlink`).
fn hyperlink(path: &[u8], t: &[u8]) -> Vec<u8> {
    let mut u = Vec::new();
    for b in full_path(path) { if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) { u.push(b) } else { u.extend(format!("%{b:02x}").as_bytes()) } }
    let mut host = [0u8; 256];
    unsafe { libc::gethostname(host.as_mut_ptr().cast(), 255) };
    let host = &host[..host.iter().position(|b| *b == 0).unwrap_or(0)];
    [b"\x1b]8;;file://", host, &u, b"\x07", t, b"\x1b]8;;\x07"].concat()
}

/// How many columns a text takes on a screen. With UTF-8 none, if something in it can't be shown: as GNU counts.
pub fn columns(b: &[u8]) -> usize {
    if b.is_ascii() {
        let n = b.iter().filter(|c| **c >= 0x20 && **c != 0x7f).count();
        return if n < b.len() && utf8_locale() { 0 } else { n };
    }
    let (mut n, mut i) = (0, 0);
    while i < b.len() {
        let k = char_len(b, i);
        let w = match std::str::from_utf8(&b[i..i + k]).ok().and_then(|s| s.chars().next()) { Some(c) if k > 1 => unsafe { wcwidth(c as u32 as i32) }, _ => if b[i] >= 0x20 && b[i] < 0x7f { 1 } else { -1 } };
        if w < 0 && utf8_locale() { return 0 }
        n += w.max(0) as usize;
        i += k;
    }
    n
}

unsafe extern "C" { fn wcwidth(c: i32) -> i32; }

/// The same for a name in a list with columns: -1 instead of none, which is what GNU goes on with.
fn width(q: &[u8]) -> isize {
    let n = columns(q);
    if n == 0 && !q.is_empty() && utf8_locale() && (q.iter().any(|b| *b < 0x20 || *b == 0x7f) || std::str::from_utf8(q).is_err()) { -1 } else { n as isize }
}

fn c_quote(b: &[u8], marks: bool, also: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(b.len() + 2);
    if marks { v.push(b'"') }
    for i in 0..b.len() { if (marks && b[i] == b'"') || also.contains(&b[i]) { v.push(b'\\'); v.push(b[i]) } else if i == 0 || !inside(b, i) { escape(&b[i..i + char_len(b, i)], &mut v, None) } }
    if marks { v.push(b'"') }
    v
}

/// Whether `i` is in the middle of a character.
fn inside(b: &[u8], i: usize) -> bool {
    b[i] & 0xc0 == 0x80 && (1..=3).any(|k| i >= k && char_len(b, i - k) > k)
}

impl Set {
    fn quote(&self, n: &[u8]) -> Vec<u8> {
        let hidden = |b: &[u8]| {
            if !self.hide_control { return b.to_vec() }
            let (mut v, mut i) = (Vec::new(), 0);
            while i < b.len() { let k = char_len(b, i); if k > 1 { v.extend_from_slice(&b[i..i + k]) } else { v.push(if (0x20..0x7f).contains(&b[i]) { b[i] } else { b'?' }) } i += k }
            v
        };
        let shell = |always: bool| {
            let needs = always || n.is_empty() || matches!(n[0], b'#' | b'~') || matches!(n, b"{" | b"}") || n.iter().any(|c| matches!(c, b' ' | b'\t' | b'\n' | b'"' | b'\'' | b'$' | b'&' | b'(' | b')' | b'*' | b';' | b'<' | b'>' | b'[' | b'\\' | b'^' | b'`' | b'|' | b'?' | b'!' | b'='));
            if !needs { return hidden(n) }
            let v = if n.contains(&b'\'') && !n.iter().any(|c| matches!(c, b'"' | b'$' | b'`' | b'\\' | b'!')) { [b"\"", n, b"\""].concat() } else { [b"'", &n.split(|b| *b == b'\'').collect::<Vec<_>>().join(&b"'\\''"[..])[..], b"'"].concat() };
            hidden(&v)
        };
        match self.style {
            Style::Literal => hidden(n),
            Style::Shell => shell(false), Style::ShellAlways => shell(true),
            Style::ShellEscape => shell_quote(n, false), Style::ShellEscapeAlways => shell_quote(n, true),
            Style::Escape => c_quote(n, false, if matches!(self.format, Format::Long | Format::One) || self.eol == 0 { b" " } else { b" " }),
            Style::C => c_quote(n, true, b""),
            Style::CMaybe => { let q = c_quote(n, true, b""); if q.len() == n.len() + 2 { n.to_vec() } else { q } }
            Style::Locale => quote(n),
        }
    }
    /// A folder's name above its list: a colon in it isn't the one behind it.
    fn heading(&self, n: &[u8]) -> Vec<u8> {
        let colon = n.contains(&b':');
        match self.style {
            Style::Escape => c_quote(n, false, b":"),
            Style::C => c_quote(n, true, b":"),
            Style::Shell if colon => { let q = self.quote(n); if matches!(q.first(), Some(b'\'' | b'"')) { q } else { [b"'", &q[..], b"'"].concat() } }
            Style::ShellEscape if colon => shell_quote(n, true),
            Style::CMaybe if colon => c_quote(n, true, b""),
            Style::Locale => { let q = quote(n); q.iter().flat_map(|b| if *b == b':' { &b"\\:"[..] } else { std::slice::from_ref(b) }).copied().collect() }
            _ => self.quote(n),
        }
    }
    fn needs_stat(&self) -> bool {
        self.format == Format::Long || self.blocks || matches!(self.sort, Sort::Size | Sort::Time) || self.context
    }
    fn stamp(&self, f: &File) -> (i64, i64) {
        // What couldn't be looked at has a time of 0.
        let Some(s) = f.st.as_ref() else { return (0, 0) };
        match self.time { Time::Modified => (s.st_mtime as i64, s.st_mtime_nsec as i64), Time::Changed => (s.st_ctime as i64, s.st_ctime_nsec as i64), Time::Used => (s.st_atime as i64, s.st_atime_nsec as i64), Time::Born => f.born.unwrap_or((-1, 0)) }
    }
    fn order(&self, files: &mut [File]) {
        let folder = |f: &File| f.kind == libc::DT_DIR || f.to.as_ref().is_some_and(|t| is(t, libc::S_IFDIR));
        if self.sort == Sort::None { return }
        files.sort_by(|a, b| {
            let first = if self.folders_first { folder(b).cmp(&folder(a)) } else { Ordering::Equal };
            let o = match self.sort {
                Sort::Size => { let n = |f: &File| f.st.as_ref().map_or(0, |s| s.st_size); n(b).cmp(&n(a)) }
                Sort::Time => self.stamp(b).cmp(&self.stamp(a)),
                Sort::Version => version_order(&a.name, &b.name),
                Sort::Extension => { let e = |n: &[u8]| n.iter().rposition(|c| *c == b'.').map(|i| n[i..].to_vec()).unwrap_or_default(); e(&a.name).cmp(&e(&b.name)) }
                Sort::Width => width(&self.quote(&a.name)).cmp(&width(&self.quote(&b.name))),
                _ => Ordering::Equal,
            }.then_with(|| a.name.cmp(&b.name));
            first.then(if self.reverse { o.reverse() } else { o })
        });
    }

    /// What stands behind a name for its kind.
    fn mark(&self, kind: u8, st: Option<&libc::stat>) -> Option<u8> {
        match kind {
            libc::DT_DIR if self.mark >= 1 => Some(b'/'),
            _ if self.mark < 2 => None,
            libc::DT_LNK => Some(b'@'), libc::DT_FIFO => Some(b'|'), libc::DT_SOCK => Some(b'='),
            libc::DT_REG if self.mark == 3 && st.is_some_and(|s| s.st_mode & 0o111 != 0) => Some(b'*'),
            _ => None,
        }
    }
    /// Whether where links lead to has to be looked at.
    fn looks(&self) -> bool {
        let on = |k| self.colors.as_ref().is_some_and(|c| c.kind(k).is_some());
        self.folders_first || on(b"or") || (on(b"ex") && self.colors.as_ref().unwrap().through()) || (on(b"mi") && self.format == Format::Long)
    }
    /// The place in the whole output, for `--dired`.
    fn place(&self, out: &[u8]) -> usize {
        self.dired.as_ref().map_or(0, |d| d.borrow().before) + out.len() - self.colors.as_ref().map_or(0, |c| c.bytes.get())
    }
    /// A name with quotes, colour and mark; `pad`: whether others in the list have quotes, so that names line up. `at`: its column.
    fn name(&self, f: &File, pad: bool, at: usize, out: &mut Vec<u8>) {
        let q = self.quote(&f.name);
        let wide = q.len() + (pad && !matches!(q.first(), Some(b'\'' | b'"'))) as usize;
        let wraps = |at: usize, n: usize| self.width > 0 && at / self.width != (at + n).saturating_sub(1) / self.width;
        if pad && !matches!(q.first(), Some(b'\'' | b'"')) { out.push(b' ') }
        let link = |t: &[u8]| if self.links { hyperlink(&f.path, t) } else { t.to_vec() };
        // The quotes that names are lined up by stay outside of the link.
        let q_link = |t: &[u8]| if self.links && pad && t.len() > 1 && matches!(t[0], b'\'' | b'"') { [&t[..1], &link(&t[1..t.len() - 1]), &t[t.len() - 1..]].concat() } else { link(t) };
        if let Some(d) = &self.dired { let p = self.place(out); d.borrow_mut().names.extend([p, p + q.len()]) }
        match &self.colors {
            Some(c) => {
                let broken = f.kind == libc::DT_LNK && f.to.is_none();
                let color = if f.kind == libc::DT_LNK && !broken && c.through() { c.of(&f.name, walk::kind(f.to.as_ref().unwrap()), f.to.as_ref(), false, false) } else { c.of(&f.name, f.kind, f.st.as_ref(), broken, false) };
                c.put(color, &q_link(&q), wraps(at, wide), out);
            }
            None => out.extend(q_link(&q)),
        }
        if self.format == Format::Long && f.kind == libc::DT_LNK {
            if f.link.is_empty() { return }
            out.extend_from_slice(b" -> ");
            let q = self.quote(&f.link);
            match &self.colors {
                Some(c) => {
                    let color = c.of(&f.link, f.to.as_ref().map_or(0, walk::kind), f.to.as_ref(), false, true);
                    c.put(color, &link(&q), wraps(at + wide + 4, q.len()), out);
                }
                None => out.extend(link(&q)),
            }
            if self.mark > 0 && let Some(t) = &f.to { out.extend(self.mark(walk::kind(t), Some(t))) }
        } else if self.mark > 0 { out.extend(self.mark(f.kind, f.st.as_ref())) }
    }

    /// `inside`: they are what is in one folder. `also`: folders that count for the columns; `quoted`: so do quotes of names that aren't there.
    fn list(&self, files: &[File], also: &[File], quoted: bool, inside: bool, who: &mut Names, out: &mut Vec<u8>) {
        if files.is_empty() { return }
        // In a list or in columns, quotes stand in front of the names, so that these line up.
        let pad = (self.width > 0 || self.format == Format::Long) && matches!(self.style, Style::Shell | Style::ShellEscape | Style::CMaybe) && !matches!(self.format, Format::Commas | Format::One)
            && (quoted || files.iter().chain(also).any(|f| matches!(self.quote(&f.name).first(), Some(b'\'' | b'"'))));
        let all = || files.iter().chain(also);
        let widest = |t: &dyn Fn(&File) -> usize| all().map(t).max().unwrap_or(0);
        let right = |out: &mut Vec<u8>, t: &[u8], w: usize| { out.resize(out.len() + w.saturating_sub(columns(t)), b' '); out.extend_from_slice(t) };
        let left = |out: &mut Vec<u8>, t: &[u8], w: usize| { out.extend_from_slice(t); out.resize(out.len() + w.saturating_sub(columns(t)), b' ') };
        let ino = |f: &File| f.st.as_ref().map_or("?".into(), |s| s.st_ino.to_string());
        let blocks = |f: &File| f.st.as_ref().map_or("?".into(), |s| self.count(s.st_blocks as u64 * 512, self.blocks_in));
        // (A folder's names one per line in no order: GNU's writes each at once, not lined up.)
        let loose = inside && self.format == Format::One && self.sort == Sort::None && !self.blocks && !self.deep;
        let (wi, wb) = (if self.inode && !loose { widest(&|f| ino(f).len()) } else { 0 }, if self.blocks { widest(&|f| blocks(f).len()) } else { 0 });
        let front = |f: &File, out: &mut Vec<u8>, line_up: bool| {
            if let Some(c) = &self.colors { c.normal(out) }
            if self.dired.is_some() { out.extend_from_slice(b"  ") }
            let start = out.len();
            if self.inode { right(out, ino(f).as_bytes(), if line_up { wi } else { 0 }); out.push(b' ') }
            if self.blocks { right(out, blocks(f).as_bytes(), if line_up { wb } else { 0 }); out.push(b' ') }
            if self.context && self.format != Format::Long { out.extend_from_slice(b"? ") }
            start
        };
        match self.format {
            Format::One => for f in files { front(f, out, true); self.name(f, pad, 0, out); out.push(self.eol) },
            Format::Long => {
                let mut user = |id: u32| if self.numeric { None } else { who.user(id) }.unwrap_or_else(|| id.to_string().into_bytes());
                let users: Vec<Vec<u8>> = all().map(|f| f.st.as_ref().map_or(b"?".to_vec(), |s| user(s.st_uid))).collect();
                let groups: Vec<Vec<u8>> = all().map(|f| f.st.as_ref().map_or(b"?".to_vec(), |s| if self.numeric { None } else { who.group(s.st_gid) }.unwrap_or_else(|| s.st_gid.to_string().into_bytes()))).collect();
                let device = |s: &libc::stat| is(s, libc::S_IFCHR) || is(s, libc::S_IFBLK);
                let size = |f: &File| f.st.as_ref().map_or("?".into(), |s| self.count(s.st_size as u64, self.sizes_in));
                let links = |f: &File| f.st.as_ref().map_or("?".into(), |s| s.st_nlink.to_string());
                let (wl, wu, wg) = (widest(&|f| links(f).len()), users.iter().map(|u| columns(u)).max().unwrap_or(0), groups.iter().map(|u| columns(u)).max().unwrap_or(0));
                let (major, minor) = (|s: &libc::stat| libc::major(s.st_rdev as _).to_string(), |s: &libc::stat| libc::minor(s.st_rdev as _).to_string());
                let of = |f: &File, g: &dyn Fn(&libc::stat) -> usize| f.st.as_ref().filter(|s| device(s)).map_or(0, |s| g(s));
                let (wa, wi2) = (widest(&|f| of(f, &|s| major(s).len())), widest(&|f| of(f, &|s| minor(s).len())));
                let ws = widest(&|f| if f.st.as_ref().is_some_and(device) { 0 } else { size(f).len() }).max(if wa > 0 { wa + 2 + wi2 } else { 0 });
                let marks = all().any(|f| f.mark != b' ');
                for (i, f) in files.iter().enumerate() {
                    let mut start = front(f, out, true);
                    match &f.st {
                        Some(s) => out.extend_from_slice(&mode(s.st_mode)),
                        None => { out.push(match f.kind { libc::DT_DIR => b'd', libc::DT_LNK => b'l', libc::DT_FIFO => b'p', libc::DT_SOCK => b's', libc::DT_CHR => b'c', libc::DT_BLK => b'b', _ => b'-' }); out.extend_from_slice(b"?????????") }
                    }
                    if marks { out.push(f.mark) }
                    out.push(b' ');
                    right(out, links(f).as_bytes(), wl);
                    out.push(b' ');
                    if self.owner { left(out, &users[i], wu); out.push(b' ') }
                    if self.group { left(out, &groups[i], wg); out.push(b' ') }
                    if self.author { left(out, &users[i], wu); out.push(b' ') }
                    if self.context { out.extend_from_slice(b"? ") }
                    // GNU's counts the columns of a name from here.
                    if self.owner || self.group || self.author || self.context { start = out.len() }
                    match f.st.as_ref().filter(|s| device(s)) {
                        Some(s) => { right(out, major(s).as_bytes(), ws - 2 - wi2); out.extend_from_slice(b", "); right(out, minor(s).as_bytes(), wi2) }
                        None => right(out, size(f).as_bytes(), ws),
                    }
                    out.push(b' ');
                    match &f.st {
                        Some(_) => {
                            let t = self.stamp(f);
                            let recent = t > (self.now.0 - 31556952 / 2, self.now.1) && t <= self.now;
                            if self.time == Time::Born && f.born.is_none() { right(out, b"?", columns(&stamp(&self.when.0, (0, 0)))) } else { out.extend(stamp(if recent { &self.when.1 } else { &self.when.0 }, t)) }
                        }
                        None => right(out, b"?", columns(&stamp(&self.when.0, (0, 0)))),
                    }
                    out.push(b' ');
                    self.name(f, pad, out.len() - start, out);
                    out.push(self.eol);
                }
            }
            Format::Commas => {
                let mut at = 0usize;
                for (i, f) in files.iter().enumerate() {
                    let w = self.cell(f, 0, 0, false);
                    if i > 0 {
                        if self.width == 0 || (at.wrapping_add(w).wrapping_add(2) < self.width && at <= usize::MAX.wrapping_sub(w).wrapping_sub(2)) { out.extend_from_slice(b", "); at = at.wrapping_add(2) } else { out.push(b','); out.push(self.eol); at = 0 }
                    }
                    front(f, out, false);
                    self.name(f, false, at, out);
                    at = at.wrapping_add(w);
                }
                out.push(self.eol);
            }
            Format::Columns | Format::Across => {
                let cells: Vec<usize> = files.iter().map(|f| self.cell(f, wi, wb, pad)).collect();
                let (rows, widths) = self.arrange(&cells);
                for r in 0..rows {
                    let mut at = 0usize;
                    for (c, w) in widths.iter().enumerate() {
                        let i = if self.format == Format::Columns { c * rows + r } else { r * widths.len() + c };
                        let Some(f) = files.get(i) else { break };
                        front(f, out, true);
                        self.name(f, pad, at, out);
                        let more = if self.format == Format::Columns { i + rows < files.len() } else { c + 1 < widths.len() && i + 1 < files.len() };
                        if !more { break }
                        if self.width == 0 { out.extend(b"  "); continue }
                        let (mut from, to) = (at.wrapping_add(cells[i]), at.wrapping_add(*w));
                        // No tabs with colours.
                        let tabs = self.tab > 0 && self.colors.is_none();
                        while from < to { if tabs && to / self.tab > (from + 1) / self.tab { out.push(b'\t'); from += self.tab - from % self.tab } else { out.push(b' '); from += 1 } }
                        at = to;
                    }
                    out.push(self.eol);
                }
            }
        }
    }
    /// How many columns a file takes in a list with several of them; may be -1, as GNU's unsigned numbers have it.
    fn cell(&self, f: &File, wi: usize, wb: usize, pad: bool) -> usize {
        let q = self.quote(&f.name);
        let mut n = (pad && !matches!(q.first(), Some(b'\'' | b'"'))) as usize;
        if self.inode { n += f.st.as_ref().map_or(1, |s| digits(s.st_ino)).max(wi) + 1 }
        if self.blocks { n += f.st.as_ref().map_or(1, |s| self.count(s.st_blocks as u64 * 512, self.blocks_in).len()).max(wb) + 1 }
        if self.context { n += 2 }
        n += self.mark(f.kind, f.st.as_ref()).is_some() as usize;
        n.wrapping_add_signed(width(&q))
    }
    /// The fewest rows that fit on the screen, and how wide the columns are.
    fn arrange(&self, cells: &[usize]) -> (usize, Vec<usize>) {
        let n = cells.len();
        if self.width == 0 { return (1, cells.iter().map(|c| c.wrapping_add(2)).collect()) }
        let most = self.width.div_ceil(3).max(1).min(n);
        for cols in (1..=most).rev() {
            let rows = n.div_ceil(cols);
            let mut w = vec![3; cols];
            let mut line = 3 * cols;
            let mut fits = true;
            for (i, c) in cells.iter().enumerate() {
                let k = if self.format == Format::Columns { i / rows } else { i % cols };
                let c = c.wrapping_add(if k == cols - 1 { 0 } else { 2 });
                if fits && c > w[k] { line = line.wrapping_add(c - w[k]); w[k] = c; fits = line < self.width }
            }
            if cols == 1 || fits { return (rows, w) }
        }
        unreachable!()
    }

    fn file(&self, name: Vec<u8>, path: Vec<u8>, kind: u8, given: bool, failed: &mut i32) -> Option<File> {
        let mut f = File { name, path, kind, st: None, link: Vec::new(), to: None, mark: b' ', born: None, lost: false };
        // Colours and marks need to know who may run it.
        let on = |of: &[&[u8; 2]]| self.colors.as_ref().is_some_and(|c| of.iter().any(|k| c.kind(k).is_some()));
        let look = given || self.needs_stat() || self.inode || kind == libc::DT_UNKNOWN || (kind == libc::DT_REG && (self.mark == 3 || on(&[b"ex", b"su", b"sg"]))) || (kind == libc::DT_DIR && on(&[b"ow", b"st", b"tw"]))
            || (kind == libc::DT_LNK && (self.looks() || self.colors.as_ref().is_some_and(Colors::through) || self.follow == Follow::All && (self.mark > 0 || self.deep || self.links || self.colors.is_some())));
        if !look { return Some(f) }
        let follow = self.follow == Follow::All || (given && (self.follow == Follow::Given || self.follow == Follow::Folders));
        let mut st = if follow { walk::stat(&f.path) } else { walk::lstat(&f.path) };
        if follow && given && self.follow == Follow::Folders && !st.as_ref().is_ok_and(|s| is(s, libc::S_IFDIR)) || (follow && !given && st.is_err()) {
            let own = walk::lstat(&f.path);
            if given || own.is_err() { st = own } else {
                self.fail(&f.path, st.err().unwrap_or(0), b"cannot access ", 1, failed);
                f.lost = true;
                return Some(f);
            }
        }
        match st {
            Ok(s) => { f.kind = walk::kind(&s); f.st = Some(s) }
            Err(e) => {
                self.fail(&f.path, e, b"cannot access ", if given { 2 } else { 1 }, failed);
                f.lost = true;
                return if given { None } else { Some(f) };
            }
        }
        let long = self.format == Format::Long;
        if f.kind == libc::DT_LNK && (long || self.looks()) {
            if long {
                match std::fs::read_link(std::ffi::OsStr::from_bytes(&f.path)) {
                    Ok(l) => f.link = l.into_os_string().into_vec(),
                    Err(e) => self.fail(&f.path, e.raw_os_error().unwrap_or(0), b"cannot read symbolic link ", 1, failed),
                }
            }
            if self.looks() || self.mark > 1 { f.to = walk::stat(&f.path).ok() }
        }
        if long && f.kind != libc::DT_LNK {
            let mut x = [0u8; 4096];
            let n = unsafe { libc::llistxattr(cstr(&f.path).as_ptr(), x.as_mut_ptr().cast(), x.len()) };
            if n > 0 {
                for a in x[..n as usize].split(|b| *b == 0) {
                    if a.starts_with(b"system.posix_acl") { f.mark = b'+' } else if a.starts_with(b"security.selinux") && f.mark == b' ' { f.mark = b'.' }
                }
            }
        }
        if self.time == Time::Born {
            let mut x = unsafe { std::mem::zeroed::<libc::statx>() };
            let flags = if f.kind != libc::DT_LNK { 0 } else { libc::AT_SYMLINK_NOFOLLOW };
            if unsafe { libc::statx(libc::AT_FDCWD, cstr(&f.path).as_ptr(), flags, libc::STATX_BTIME, &mut x) } == 0 && x.stx_mask & libc::STATX_BTIME != 0 { f.born = Some((x.stx_btime.tv_sec, x.stx_btime.tv_nsec as i64)) }
        }
        Some(f)
    }
    fn fail(&self, path: &[u8], e: i32, what: &[u8], code: i32, failed: &mut i32) {
        warn([what, &quoted(path), b": ", error_text(e).as_bytes()].concat());
        *failed = (*failed).max(code);
    }
}

/// A time by a format of `date`'s, with `%N` for the parts of a second.
fn stamp(format: &[u8], t: (i64, i64)) -> Vec<u8> {
    let ns = format!("{:09}", t.1);
    let f = format.split(|b| *b == b'%').collect::<Vec<_>>();
    let mut v = f[0].to_vec();
    let mut skip = false;
    for p in &f[1..] {
        if skip { v.extend_from_slice(b"%%"); v.extend_from_slice(p); skip = false; continue }
        if p.is_empty() { skip = true; continue }
        if let Some(rest) = p.strip_prefix(b"N") { v.extend(ns.as_bytes()); v.extend_from_slice(rest) } else { v.push(b'%'); v.extend_from_slice(p) }
    }
    if v.is_empty() { return v }
    strftime(&cstr(&v), &local_time(t.0))
}

const LONG: &[opts::Long] = &[
    ("all", 0, 'a' as i32), ("almost-all", 0, 'A' as i32), ("author", 0, L), ("block-size", 1, L + 1), ("classify", 2, L + 2), ("color", 2, L + 3), ("context", 0, 'Z' as i32), ("dereference", 0, 'L' as i32),
    ("dereference-command-line", 0, 'H' as i32), ("dereference-command-line-symlink-to-dir", 0, L + 4), ("directory", 0, 'd' as i32), ("dired", 0, 'D' as i32), ("escape", 0, 'b' as i32), ("file-type", 0, L + 5),
    ("format", 1, L + 6), ("full-time", 0, L + 7), ("group-directories-first", 0, L + 8), ("hide", 1, L + 9), ("hide-control-chars", 0, 'q' as i32), ("human-readable", 0, 'h' as i32), ("hyperlink", 2, L + 10),
    ("ignore", 1, 'I' as i32), ("ignore-backups", 0, 'B' as i32), ("indicator-style", 1, L + 11), ("inode", 0, 'i' as i32), ("kibibytes", 0, 'k' as i32), ("literal", 0, 'N' as i32), ("no-group", 0, 'G' as i32),
    ("numeric-uid-gid", 0, 'n' as i32), ("quote-name", 0, 'Q' as i32), ("quoting-style", 1, L + 12), ("recursive", 0, 'R' as i32), ("reverse", 0, 'r' as i32), ("show-control-chars", 0, L + 13), ("si", 0, L + 14),
    ("size", 0, 's' as i32), ("sort", 1, L + 15), ("tabsize", 1, 'T' as i32), ("time", 1, L + 16), ("time-style", 1, L + 17), ("width", 1, 'w' as i32), ("zero", 0, L + 18),
];

const STYLES: &[(&str, Style)] = &[("literal", Style::Literal), ("shell", Style::Shell), ("shell-always", Style::ShellAlways), ("shell-escape", Style::ShellEscape), ("shell-escape-always", Style::ShellEscapeAlways),
    ("c", Style::C), ("c-maybe", Style::CMaybe), ("escape", Style::Escape), ("locale", Style::Locale), ("clocale", Style::Locale)];
const WHEN: &[(&str, u8)] = &[("always", 2), ("yes", 2), ("force", 2), ("never", 0), ("no", 0), ("none", 0), ("auto", 1), ("tty", 1), ("if-tty", 1)];

/// A width as C has numbers: `0x10` and `010` too. What is too large becomes 0, which is no limit.
fn any_base(v: &[u8]) -> Option<usize> {
    let (d, base) = match v { [b'0', b'x' | b'X', d @ ..] => (d, 16), [b'0', d @ ..] if !d.is_empty() => (d, 8), d => (d, 10) };
    if d.is_empty() || !d.iter().all(|b| (*b as char).is_digit(base)) { return None }
    let n = d.iter().fold(0u64, |n, b| n.saturating_mul(base as u64).saturating_add((*b as char).to_digit(base).unwrap() as u64));
    Some(if n > i64::MAX as u64 { 0 } else { n as usize })
}

/// `as_`: 0 for `ls`, 1 for `dir`, 2 for `vdir`.
pub fn ls(args: &[&'static [u8]], as_: u8) -> i32 {
    let tty = unsafe { libc::isatty(1) } == 1;
    let f = opts::read(args, "abcdfghiklmnopqrstuvw:xABCDFGHI:LNQRST:UXZ1", LONG, 2);
    let mut s = Set {
        format: match as_ { 1 => Format::Columns, 2 => Format::Long, _ if tty => Format::Columns, _ => Format::One }, sort: Sort::Name, reverse: false, time: Time::Modified,
        style: if as_ > 0 { Style::Escape } else if tty { Style::ShellEscape } else { Style::Literal }, hide_control: tty && as_ == 0, follow: Follow::Folders,
        all: 0, dirs: false, folders_first: false, inode: false, blocks: false, deep: false, owner: true, group: true, author: false, numeric: false, context: false, mark: 0,
        blocks_in: Unit::Size(1024), sizes_in: Unit::Size(1), unit_text: String::new(), width: 80, tab: 8, colors: None, links: false, eol: b'\n', when: (Vec::new(), Vec::new()), hide: Vec::new(), ignore: Vec::new(), now: now(), dired: None,
    };
    if let Some(v) = var("QUOTING_STYLE") {
        match STYLES.iter().find(|x| x.0.as_bytes() == v) { Some(x) => s.style = x.1, None => warn([b"ignoring invalid value of environment variable QUOTING_STYLE: ", &quote(v)[..]].concat()) }
    }
    let mut asked = None;
    if tty {
        let mut w = unsafe { std::mem::zeroed::<libc::winsize>() };
        if unsafe { libc::ioctl(1, libc::TIOCGWINSZ as _, &mut w) } == 0 && w.ws_col > 0 { asked = Some(w.ws_col as usize) }
    }
    if let Some(n) = var("COLUMNS").and_then(any_base) { asked = Some(n) }
    if let Some(n) = var("TABSIZE").and_then(any_base) { s.tab = n }
    if var("POSIXLY_CORRECT").is_some() { s.blocks_in = Unit::Size(512) }
    for v in ["LS_BLOCK_SIZE", "BLOCK_SIZE", "BLOCKSIZE"] {
        if let Some((u, t)) = var(v).and_then(unit) { if v != "BLOCKSIZE" { s.sizes_in = u } s.blocks_in = u; s.unit_text = t; break }
    }
    let (mut sort, mut time_set, mut follow, mut k, mut style_set, mut sized) = (None, false, None, false, None::<&'static [u8]>, false);
    for (c, v) in f.opts {
        let on = |v: Option<&'static [u8]>, o: &str| match v { None => true, Some(v) => { let w = opts::word(o, v, WHEN, 1); w == 2 || (w == 1 && tty) } };
        match c - L {
            0 => s.author = true,
            1 => match unit(v.unwrap()) { Some((u, t)) => { s.sizes_in = u; s.blocks_in = u; s.unit_text = t; sized = true } None => die(2, [b"invalid --block-size argument ", &quoted(v.unwrap())[..]].concat()) },
            2 => if on(v, "--classify") { s.mark = 3 },
            3 => s.colors = if on(v, "--color") { Some(Colors::new()) } else { None },
            4 => follow = Some(Follow::Folders),
            5 => s.mark = 2,
            6 => s.format = opts::word("--format", v.unwrap(), &[("verbose", Format::Long), ("long", Format::Long), ("commas", Format::Commas), ("horizontal", Format::Across), ("across", Format::Across), ("vertical", Format::Columns), ("single-column", Format::One)], 1),
            7 => { s.format = Format::Long; style_set = Some(b"full-iso") }
            8 => s.folders_first = true,
            9 => s.hide.push(Glob::new(v.unwrap())),
            10 => s.links = on(v, "--hyperlink"),
            11 => s.mark = opts::word("--indicator-style", v.unwrap(), &[("none", 0), ("slash", 1), ("file-type", 2), ("classify", 3)], 1),
            12 => s.style = opts::word("--quoting-style", v.unwrap(), STYLES, 1),
            13 => s.hide_control = false,
            14 => { s.sizes_in = Unit::Human(1000); s.blocks_in = Unit::Human(1000); sized = true }
            15 => sort = Some(opts::word("--sort", v.unwrap(), &[("none", Sort::None), ("size", Sort::Size), ("time", Sort::Time), ("version", Sort::Version), ("extension", Sort::Extension), ("name", Sort::Name), ("width", Sort::Width)], 1)),
            16 => { time_set = true; s.time = opts::word("--time", v.unwrap(), &[("atime", Time::Used), ("access", Time::Used), ("use", Time::Used), ("ctime", Time::Changed), ("status", Time::Changed), ("mtime", Time::Modified), ("modification", Time::Modified), ("birth", Time::Born), ("creation", Time::Born)], 1) }
            17 => style_set = v,
            18 => { s.eol = 0; if s.format != Format::Long { s.format = Format::One } s.colors = None; s.style = Style::Literal; s.hide_control = false }
            _ => match c as u8 {
                b'a' => s.all = 2, b'A' => s.all = 1, b'b' => s.style = Style::Escape, b'B' => { s.ignore.push(Glob::new(b"*~")); s.ignore.push(Glob::new(b".*~")) }
                b'c' => { s.time = Time::Changed; time_set = true } b'C' => s.format = Format::Columns, b'd' => s.dirs = true, b'D' => { s.format = Format::Long; s.links = false; s.dired = Some(RefCell::default()) }
                b'f' => { s.all = 2; sort = Some(Sort::None) } b'F' => s.mark = 3, b'g' => { s.format = Format::Long; s.owner = false } b'G' => s.group = false,
                b'h' => { s.sizes_in = Unit::Human(1024); s.blocks_in = Unit::Human(1024); sized = true } b'H' => follow = Some(Follow::Given), b'i' => s.inode = true, b'I' => s.ignore.push(Glob::new(v.unwrap())),
                b'k' => k = true, b'l' => s.format = Format::Long, b'L' => follow = Some(Follow::All), b'm' => s.format = Format::Commas, b'n' => { s.numeric = true; s.format = Format::Long }
                b'N' => s.style = Style::Literal, b'o' => { s.format = Format::Long; s.group = false } b'p' => s.mark = 1, b'q' => s.hide_control = true, b'Q' => s.style = Style::C,
                b'r' => s.reverse = true, b'R' => s.deep = true, b's' => s.blocks = true, b'S' => sort = Some(Sort::Size), b't' => sort = Some(Sort::Time),
                b'T' => s.tab = any_base(v.unwrap()).unwrap_or_else(|| die(2, [b"invalid tab size: ", &quote(v.unwrap())[..]].concat())),
                b'u' => { s.time = Time::Used; time_set = true } b'U' => sort = Some(Sort::None), b'v' => sort = Some(Sort::Version),
                b'w' => asked = Some(any_base(v.unwrap()).unwrap_or_else(|| die(2, [b"invalid line width: ", &quote(v.unwrap())[..]].concat()))),
                b'x' => s.format = Format::Across, b'X' => sort = Some(Sort::Extension), b'Z' => s.context = true, b'1' => if s.format != Format::Long { s.format = Format::One }, _ => {}
            },
        }
    }
    if var("LS_COLORS").is_none() && !known_terminal() { s.colors = None }
    if s.format != Format::Long || s.links { s.dired = None }
    if s.dired.is_some() && s.eol == 0 { die(2, "--dired and --zero are incompatible") }
    if k && !sized { s.blocks_in = Unit::Size(1024) }
    if let Some(w) = asked { s.width = w }
    // A time alone means sorting by it, unless it is shown.
    s.sort = sort.unwrap_or(if time_set && s.format != Format::Long { Sort::Time } else { Sort::Name });
    s.follow = follow.unwrap_or(if s.dirs || s.mark == 3 || s.format == Format::Long { Follow::No } else { Follow::Folders });
    if s.format == Format::Long {
        let style = style_set.or(var("TIME_STYLE")).unwrap_or(b"locale");
        let style = match style.strip_prefix(b"posix-") { Some(_) => b"locale", None => style };
        s.when = if let Some(f) = style.strip_prefix(b"+") { let mut p = f.splitn(2, |b| *b == b'\n'); let a = p.next().unwrap().to_vec(); let b = p.next().map_or(a.clone(), <[u8]>::to_vec); (a, b) } else {
            let t = |a: &str, b: &str| (a.as_bytes().to_vec(), b.as_bytes().to_vec());
            match style {
                b"full-iso" => t("%Y-%m-%d %H:%M:%S.%N %z", "%Y-%m-%d %H:%M:%S.%N %z"),
                b"long-iso" => t("%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M"),
                b"iso" => t("%Y-%m-%d ", "%m-%d %H:%M"),
                b"locale" => t("%b %e  %Y", "%b %e %H:%M"),
                _ => {
                    say(&[prog(), b": invalid argument ", &quote(style)[..], b" for ", &quote(b"time style"), b"\nValid arguments are:\n  - [posix-]full-iso\n  - [posix-]long-iso\n  - [posix-]iso\n  - [posix-]locale\n  - +FORMAT (e.g., +%H:%M) for a 'date'-style format\n"].concat());
                    opts::usage(2)
                }
            }
        };
    }
    walk::set_locale();
    let mut names = f.rest;
    let given = names.len();
    if names.is_empty() { names.push(b".") }
    let (mut who, mut out, mut failed) = (Names::default(), Out::new(2), 0);
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    for n in &names {
        if s.links && n.is_empty() { s.fail(n, libc::ENOENT, b"error canonicalizing ", 1, &mut failed) }
        let Some(f) = s.file(n.to_vec(), n.to_vec(), libc::DT_UNKNOWN, true, &mut failed) else { continue };
        if f.kind == libc::DT_DIR && !s.dirs { dirs.push(f) } else { files.push(f) }
    }
    s.order(&mut files);
    s.order(&mut dirs);
    let mut text = Vec::new();
    let quoted = names.iter().any(|n| matches!(s.quote(n).first(), Some(b'\'' | b'"')));
    s.list(&files, &dirs, quoted, false, &mut who, &mut text);
    let headings = given > 1 || s.deep || (failed > 0 && given > 0 && given > 1);
    let mut first = files.is_empty();
    // The next one is at the end.
    let mut todo: Vec<(File, Vec<(u64, u64)>)> = dirs.into_iter().rev().map(|d| (d, Vec::new())).collect();
    let mut space = Vec::new();
    let mut code = failed;
    while let Some((d, mut above)) = todo.pop() {
        if let Some(d) = &s.dired { d.borrow_mut().before += text.len() }
        out.put(&text);
        text.clear();
        let found = match walk::entries_all(&d.path, &mut space) {
            Ok(f) => f,
            Err(e) => { out.flush(); s.fail(&d.path, e, b"cannot open directory ", if above.is_empty() { 2 } else { 1 }, &mut code); continue }
        };
        if s.deep {
            let own = walk::stat(&d.path).map(|s| walk::id(&s)).unwrap_or_default();
            if above.contains(&own) { out.flush(); warn([&quoted_if(&d.path)[..], b": not listing already-listed directory"].concat()); code = 2; continue }
            above.push(own);
        }
        if headings {
            if !first { text.push(b'\n') }
            let q = s.heading(&d.name);
            if let Some(d) = &s.dired {
                text.extend_from_slice(b"  ");
                let p = s.place(&text);
                d.borrow_mut().folders.extend([p, p + q.len()]);
            }
            text.extend(if s.links { hyperlink(&d.path, &q) } else { q });
            text.extend_from_slice(b":\n");
        }
        first = false;
        let mut inside = Vec::new();
        for e in found {
            if e.name[0] == b'.' && (s.all == 0 || (s.all == 1 && matches!(&e.name[..], b"." | b".."))) { continue }
            if s.ignore.iter().any(|g| ignores(g, &e.name)) || (s.all == 0 && s.hide.iter().any(|g| ignores(g, &e.name))) { continue }
            let path = if &d.path[..] == b"." { e.name.clone() } else { join(&d.path, &e.name) };
            if let Some(mut f) = s.file(e.name, path, e.kind, false, &mut code) {
                if s.inode && f.st.is_none() && !f.lost { f.st = walk::lstat(&f.path).ok() }
                inside.push(f);
            }
        }
        s.order(&mut inside);
        if s.format == Format::Long || s.blocks {
            let blocks: u64 = inside.iter().filter_map(|f| f.st.as_ref()).map(|s| s.st_blocks as u64).sum();
            if s.dired.is_some() { text.extend_from_slice(b"  ") }
            text.extend_from_slice(format!("total {}", s.count(blocks * 512, s.blocks_in)).as_bytes());
            text.push(s.eol);
        }
        s.list(&inside, &[], false, true, &mut who, &mut text);
        if s.deep {
            for f in inside.into_iter().rev() {
                if f.kind != libc::DT_DIR || matches!(&f.name[..], b"." | b"..") { continue }
                let path = join(&d.path, &f.name);
                todo.push((File { name: join(&d.name, &f.name), path, ..f }, above.clone()));
            }
        }
    }
    // Whatever starts and ends a colour here, the last word is that there is none.
    if let Some(c) = s.colors.as_ref().filter(|c| c.used.get() && (c.kinds[b"lc"] != b"\x1b[" || c.kinds[b"rc"] != b"m")) { c.start(b"", &mut text) }
    if let Some(d) = &s.dired {
        let d = d.borrow();
        for (what, places) in [("//DIRED//", &d.names), ("//SUBDIRED//", &d.folders)] {
            if !places.is_empty() { text.extend_from_slice(format!("{what}{}\n", places.iter().map(|p| format!(" {p}")).collect::<String>()).as_bytes()) }
        }
        text.extend_from_slice(format!("//DIRED-OPTIONS// --quoting-style={}\n", STYLES.iter().find(|x| x.1 == s.style).unwrap().0).as_bytes());
    }
    out.put(&text);
    out.flush();
    code
}

/// Patterns don't fit hidden names unless they start with a dot, too.
fn ignores(g: &Glob, name: &[u8]) -> bool {
    match g {
        Glob::Any(p, _) => unsafe { libc::fnmatch(p.as_ptr(), cstr(name).as_ptr(), libc::FNM_PERIOD) == 0 },
        Glob::Ends(_) | Glob::Has(_) => name[0] != b'.' && g.fits(name),
        g => g.fits(name),
    }
}
