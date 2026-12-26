use crate::util::*;
use crate::walk::{self, join};
use std::cmp::Ordering;
use std::collections::HashMap;

struct File { name: Vec<u8>, path: Vec<u8>, st: Option<libc::stat> }

#[derive(Default)]
struct Set { long: bool, all: bool, most: bool, dirs: bool, time: bool, size: bool, reverse: bool, human: bool }

fn human(n: u64) -> String {
    if n < 1024 { return n.to_string() }
    let (mut unit, mut k) = (1024u64, 0);
    while n.div_ceil(unit) >= 1024 && k < 5 && n >= unit * 1024 { unit *= 1024; k += 1 }
    let mut tenths = (n as u128 * 10).div_ceil(unit as u128) as u64;
    if tenths > 100 { tenths = n.div_ceil(unit) * 10 }
    if tenths >= 10240 && k < 5 { tenths = 10; k += 1 }
    let u = b"KMGTPE"[k] as char;
    if tenths < 100 { format!("{}.{}{u}", tenths / 10, tenths % 10) } else { format!("{}{u}", tenths / 10) }
}

fn mode(m: libc::mode_t) -> [u8; 10] {
    let mut s = *b"----------";
    s[0] = match m & libc::S_IFMT { libc::S_IFDIR => b'd', libc::S_IFLNK => b'l', libc::S_IFIFO => b'p', libc::S_IFSOCK => b's', libc::S_IFCHR => b'c', libc::S_IFBLK => b'b', _ => b'-' };
    for i in 0..9 { if m & (0o400 >> i) != 0 { s[i + 1] = b"rwx"[i % 3] } }
    for (bit, at, c) in [(libc::S_ISUID, 3, b's'), (libc::S_ISGID, 6, b's'), (libc::S_ISVTX, 9, b't')] {
        if m & bit != 0 { s[at] = if s[at] == b'x' { c } else { c.to_ascii_uppercase() } }
    }
    s
}

struct Names { users: HashMap<u32, Vec<u8>>, groups: HashMap<u32, Vec<u8>>, now: i64 }

impl Names {
    /// Only what is in /etc: other sources only GNU's ls can ask.
    fn get(map: &mut HashMap<u32, Vec<u8>>, file: &str, id: u32) -> Result<Vec<u8>, Gnu> {
        if map.is_empty() {
            for l in std::fs::read(file).map_err(|_| Gnu)?.split(|b| *b == b'\n') {
                let mut f = l.split(|b| *b == b':');
                if let (Some(n), Some(_), Some(Ok(i))) = (f.next(), f.next(), f.next().map(parse)) { map.entry(i as u32).or_insert(n.to_vec()); }
            }
        }
        map.get(&id).cloned().ok_or(Gnu)
    }
    /// `also` only counts for how wide the columns are.
    fn list(&mut self, files: &[File], also: &[File], set: &Set, out: &mut Vec<u8>) -> Result<(), Gnu> {
        if !set.long {
            for f in files { out.extend_from_slice(&f.name); out.push(b'\n') }
            return Ok(());
        }
        let mut rows = Vec::new();
        for f in files.iter().chain(if files.is_empty() { &[] } else { also }) {
            let st = f.st.as_ref().unwrap();
            if is(st, libc::S_IFCHR) || is(st, libc::S_IFBLK) { return Err(Gnu) }
            let path = std::ffi::CString::new(&f.path[..]).unwrap();
            let mut x = [0u8; 1024];
            let n = unsafe { libc::llistxattr(path.as_ptr(), x.as_mut_ptr().cast(), x.len()) };
            // Marks for access lists and the like.
            if n > 0 && x[..n as usize].split(|b| *b == 0).any(|a| a.starts_with(b"system.") || a.starts_with(b"security.selinux")) { return Err(Gnu) }
            if n < 0 && errno() == libc::ERANGE { return Err(Gnu) }
            let mut link = Vec::new();
            if is(st, libc::S_IFLNK) {
                use std::os::unix::ffi::{OsStrExt, OsStringExt};
                link = std::fs::read_link(std::ffi::OsStr::from_bytes(&f.path)).map_err(|_| Gnu)?.into_os_string().into_vec();
            }
            rows.push((
                st.st_nlink.to_string(), Self::get(&mut self.users, "/etc/passwd", st.st_uid)?, Self::get(&mut self.groups, "/etc/group", st.st_gid)?,
                if set.human { human(st.st_size as u64) } else { st.st_size.to_string() }, link,
            ));
        }
        let w = |f: fn(&(String, Vec<u8>, Vec<u8>, String, Vec<u8>)) -> usize| rows.iter().map(f).max().unwrap_or(0);
        let (wl, wu, wg, ws) = (w(|r| r.0.len()), w(|r| r.1.len()), w(|r| r.2.len()), w(|r| r.3.len()));
        let pad = |out: &mut Vec<u8>, n: usize| out.resize(out.len() + n, b' ');
        for (f, r) in files.iter().zip(&rows) {
            let st = f.st.as_ref().unwrap();
            out.extend_from_slice(&mode(st.st_mode));
            out.push(b' ');
            pad(out, wl - r.0.len());
            out.extend_from_slice(r.0.as_bytes());
            out.push(b' ');
            out.extend_from_slice(&r.1);
            pad(out, wu - r.1.len() + 1);
            out.extend_from_slice(&r.2);
            pad(out, wg - r.2.len() + 1 + ws - r.3.len());
            out.extend_from_slice(r.3.as_bytes());
            out.push(b' ');
            let t = st.st_mtime;
            let mut tm = unsafe { std::mem::zeroed::<libc::tm>() };
            unsafe { libc::localtime_r(&t, &mut tm) };
            let recent = t > self.now - 31556952 / 2 && t <= self.now;
            let mut b = [0u8; 40];
            let n = unsafe { libc::strftime(b.as_mut_ptr().cast(), b.len(), if recent { c"%b %e %H:%M" } else { c"%b %e  %Y" }.as_ptr(), &tm) };
            out.extend_from_slice(&b[..n]);
            out.push(b' ');
            out.extend_from_slice(&f.name);
            if is(st, libc::S_IFLNK) { out.extend_from_slice(b" -> "); out.extend_from_slice(&r.4) }
            out.push(b'\n');
        }
        Ok(())
    }
}

fn order(files: &mut [File], set: &Set) {
    files.sort_by(|a, b| {
        let key = |f: &File| { let s = f.st.as_ref().unwrap(); if set.time { (s.st_mtime as i64, s.st_mtime_nsec as i64) } else { (s.st_size as i64, 0) } };
        let o = if set.time || set.size { key(b).cmp(&key(a)) } else { Ordering::Equal }.then_with(|| a.name.cmp(&b.name));
        if set.reverse { o.reverse() } else { o }
    });
}

pub fn ls(args: &[&'static [u8]]) -> Res {
    if unsafe { libc::isatty(1) } == 1 || ["QUOTING_STYLE", "TIME_STYLE", "BLOCK_SIZE", "BLOCKSIZE", "LS_BLOCK_SIZE"].iter().any(|v| var(v).is_some()) { return Err(Gnu) }
    let (mut set, mut names) = (Set::default(), Vec::new());
    let mut i = 0;
    while i < args.len() {
        let a = args[i];
        i += 1;
        if a == b"--" { names.extend(&args[i..]); break }
        if a.len() < 2 || a[0] != b'-' { names.push(a); continue }
        for c in &a[1..] {
            match c {
                b'l' => set.long = true, b'a' => set.all = true, b'A' => set.most = true, b'd' => set.dirs = true, b'1' => {}
                b't' => { set.time = true; set.size = false }
                b'S' => { set.size = true; set.time = false }
                b'r' => set.reverse = true, b'h' => set.human = true,
                _ => return Err(Gnu),
            }
        }
    }
    let stats = set.long || set.time || set.size;
    if names.is_empty() { names.push(b".") }
    let mut now = unsafe { std::mem::zeroed::<libc::timespec>() };
    unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut now) };
    let mut who = Names { users: HashMap::new(), groups: HashMap::new(), now: now.tv_sec as i64 };
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    for n in &names {
        let own = walk::lstat(n).map_err(|_| Gnu)?;
        // Links lead to their folder, except in a long list.
        let mut to = own;
        if is(&own, libc::S_IFLNK) && !set.dirs && !set.long {
            let c = std::ffi::CString::new(*n).unwrap();
            if unsafe { libc::stat(c.as_ptr(), &mut to) } < 0 || !is(&to, libc::S_IFDIR) { to = own }
        }
        let f = File { name: n.to_vec(), path: n.to_vec(), st: Some(if set.long { own } else { to }) };
        if is(&to, libc::S_IFDIR) && !set.dirs { dirs.push(f) } else { files.push(f) }
    }
    order(&mut files, &set);
    order(&mut dirs, &set);
    let mut out = Vec::new();
    who.list(&files, &dirs, &set, &mut out)?;
    let mut space = Vec::new();
    for (k, d) in dirs.iter().enumerate() {
        if names.len() > 1 {
            if k > 0 || !files.is_empty() { out.push(b'\n') }
            out.extend_from_slice(&d.name);
            out.extend_from_slice(b":\n");
        }
        let mut inside: Vec<File> = Vec::new();
        let found = walk::entries(&d.path, &mut space).map_err(|_| Gnu)?;
        let own = if set.all { &[&b"."[..], b".."][..] } else { &[] };
        for n in own.iter().map(|n| n.to_vec()).chain(found.into_iter().map(|e| e.name)) {
            if n[0] == b'.' && !set.all && !set.most { continue }
            let path = join(&d.path, &n);
            let st = if stats { Some(walk::lstat(&path).map_err(|_| Gnu)?) } else { None };
            inside.push(File { name: n, path, st });
        }
        order(&mut inside, &set);
        if set.long {
            let blocks: u64 = inside.iter().map(|f| f.st.as_ref().unwrap().st_blocks as u64).sum();
            out.extend_from_slice(format!("total {}\n", if set.human { human(blocks * 512) } else { blocks.div_ceil(2).to_string() }).as_bytes());
        }
        who.list(&inside, &[], &set, &mut out)?;
    }
    let mut o = Out::new("ls", 2);
    o.put(&out);
    o.flush();
    Ok(0)
}
