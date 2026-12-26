//! sort: by bytes or by number, reversed, without doubles.
use crate::util::*;
use std::cmp::Ordering;

/// A number as `sort -n` reads it: sign, digits in front of the point without zeros at the start, digits behind it
/// without zeros at the end.
type Num<'a> = (bool, &'a [u8], &'a [u8]);

fn num(l: &[u8]) -> Num<'_> {
    let l = &l[l.iter().position(|b| !matches!(b, b' ' | b'\t')).unwrap_or(l.len())..];
    let (neg, l) = if l.first() == Some(&b'-') { (true, &l[1..]) } else { (false, l) };
    let zeros = l.iter().position(|b| *b != b'0').unwrap_or(l.len());
    let l = &l[zeros..];
    let whole = l.iter().position(|b| !b.is_ascii_digit()).unwrap_or(l.len());
    let rest = l[whole..].strip_prefix(b".").unwrap_or(b"");
    let part = &rest[..rest.iter().position(|b| !b.is_ascii_digit()).unwrap_or(rest.len())];
    let part = &part[..part.iter().rposition(|b| *b != b'0').map_or(0, |i| i + 1)];
    (neg && !(whole == 0 && part.is_empty()), &l[..whole], part)
}

fn by_num(a: &Num, b: &Num) -> Ordering {
    match (a.0, b.0) { (true, false) => return Ordering::Less, (false, true) => return Ordering::Greater, _ => {} }
    let o = a.1.len().cmp(&b.1.len()).then_with(|| a.1.cmp(b.1)).then_with(|| a.2.cmp(b.2));
    if a.0 { o.reverse() } else { o }
}

/// The first bytes as a number: most comparisons end there.
fn start(l: &[u8]) -> u64 {
    let mut b = [0; 8];
    let n = l.len().min(8);
    b[..n].copy_from_slice(&l[..n]);
    u64::from_be_bytes(b)
}

/// Sorts large amounts on all cores: parts first, then two of them into one at a time.
fn sort_all(v: &mut Vec<(u64, &[u8])>) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(16);
    if v.len() < 20000 || cores < 2 { return v.sort_unstable() }
    let parts = cores.next_power_of_two();
    let mut size = v.len().div_ceil(parts);
    std::thread::scope(|s| for part in v.chunks_mut(size) { s.spawn(|| part.sort_unstable()); });
    let mut other = vec![(0u64, &b""[..]); v.len()];
    while size < v.len() {
        std::thread::scope(|s| {
            for (from, to) in v.chunks(size * 2).zip(other.chunks_mut(size * 2)) {
                s.spawn(move || {
                    let (a, b) = from.split_at(size.min(from.len()));
                    // Both halves of the result at once, from the two ends.
                    let (low, high) = to.split_at_mut(from.len() / 2);
                    std::thread::scope(|s| {
                        s.spawn(|| {
                            let (mut i, mut k) = (0, 0);
                            for t in low { if k == b.len() || (i < a.len() && a[i] <= b[k]) { *t = a[i]; i += 1 } else { *t = b[k]; k += 1 } }
                        });
                        let (mut i, mut k) = (a.len(), b.len());
                        for t in high.iter_mut().rev() { if i == 0 || (k > 0 && b[k - 1] >= a[i - 1]) { k -= 1; *t = b[k] } else { i -= 1; *t = a[i] } }
                    });
                });
            }
        });
        std::mem::swap(v, &mut other);
        size *= 2;
    }
}

pub fn sort(args: &[&'static [u8]]) -> Res {
    let (mut unique, mut numeric, mut reverse) = (false, false, false);
    let mut names = Vec::new();
    for a in args {
        if a.len() < 2 || a[0] != b'-' { names.push(*a); continue }
        for c in &a[1..] { match c { b'u' => unique = true, b'n' => numeric = true, b'r' => reverse = true, _ => return Err(Gnu) } }
    }
    let files = open_all(&names)?;
    // GNU puts what doesn't fit in memory on the disk.
    const MOST: usize = 256 << 20;
    if files.iter().map(|f| f.size).sum::<u64>() > MOST as u64 { return Err(Gnu) }
    let mut buf = Vec::new();
    for f in &files {
        if f.regular { f.read_all(&mut buf) } else {
            while f.read(&mut buf, 1 << 16) > 0 {
                if buf.len() > MOST { return Err(if files.len() == 1 && f.fd == 0 { refeed(&buf) } else { Gnu }) }
            }
        }
        if buf.last().is_some_and(|b| *b != b'\n') { buf.push(b'\n') }
    }
    let mut out = Out::new("sort", 2);
    if buf.is_empty() { return Ok(0) }
    let lines = buf[..buf.len() - 1].split(|b| *b == b'\n');
    let mut put = |l: &[u8]| { out.put(l); out.byte(b'\n') };
    if numeric {
        let mut v: Vec<(Num, &[u8])> = lines.map(|l| (num(l), l)).collect();
        let key = |a: &(Num, &[u8]), b: &(Num, &[u8])| if reverse { by_num(&b.0, &a.0) } else { by_num(&a.0, &b.0) };
        if unique {
            v.sort_by(key);
            v.dedup_by(|b, a| by_num(&a.0, &b.0).is_eq());
        } else {
            v.sort_by(|a, b| key(a, b).then_with(|| if reverse { b.1.cmp(a.1) } else { a.1.cmp(b.1) }));
        }
        for (_, l) in v { put(l) }
    } else {
        // What all lines start with doesn't decide anything.
        let mut same = lines.clone().next().unwrap_or(b"");
        for l in lines.clone() {
            if !l.starts_with(same) { same = &same[..same.iter().zip(l).position(|(a, b)| a != b).unwrap_or(l.len().min(same.len()))] }
            if same.is_empty() { break }
        }
        let skip = same.len();
        let mut v: Vec<(u64, &[u8])> = lines.map(|l| (start(&l[skip..]), l)).collect();
        sort_all(&mut v);
        if unique { v.dedup_by(|a, b| a.1 == b.1) }
        if reverse { for (_, l) in v.iter().rev() { put(l) } } else { for (_, l) in &v { put(l) } }
    }
    out.flush();
    Ok(0)
}
