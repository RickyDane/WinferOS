use crate::opts::{self, L, bad};
use crate::runs::{BLOCK, Disk, Entry, Held, Source, forever, free_memory};
use crate::small::Lines;
use crate::util::*;
use memchr::{memchr, memchr_iter};
use std::cell::LazyCell;
use std::cmp::Ordering::{self, *};

/// A number as `sort -n` reads it: sign, digits in front of the point without zeros at the start, digits behind it
/// without zeros at the end.
type Num<'a> = (bool, &'a [u8], &'a [u8]);

fn blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n')
}

fn skip_blanks(l: &[u8]) -> &[u8] {
    &l[l.iter().position(|b| !blank(*b)).unwrap_or(l.len())..]
}

/// The number and what follows it.
fn num(l: &[u8]) -> (Num<'_>, &[u8]) {
    let l = skip_blanks(l);
    let (neg, l) = if l.first() == Some(&b'-') { (true, &l[1..]) } else { (false, l) };
    let zeros = l.iter().position(|b| *b != b'0').unwrap_or(l.len());
    let l = &l[zeros..];
    let whole = l.iter().position(|b| !b.is_ascii_digit()).unwrap_or(l.len());
    let rest = l[whole..].strip_prefix(b".").unwrap_or(b"");
    let part = &rest[..rest.iter().position(|b| !b.is_ascii_digit()).unwrap_or(rest.len())];
    let after = if l.get(whole) == Some(&b'.') { &rest[part.len()..] } else { &l[whole..] };
    let part = &part[..part.iter().rposition(|b| *b != b'0').map_or(0, |i| i + 1)];
    ((neg && !(whole == 0 && part.is_empty()), &l[..whole], part), after)
}

fn by_num(a: &Num, b: &Num) -> Ordering {
    match (a.0, b.0) { (true, false) => return Less, (false, true) => return Greater, _ => {} }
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

#[derive(Clone, Copy, Default, PartialEq)]
struct How { blanks: bool, end_blanks: bool, dictionary: bool, fold: bool, printing: bool, reverse: bool, kind: u8, all: u8 }

impl How {
    /// Nothing is left out, and upper case stays apart from lower case.
    fn whole(&self) -> bool {
        !self.dictionary && !self.fold && !self.printing
    }
    fn keeps(&self, c: u8) -> bool {
        if self.dictionary { c.is_ascii_alphanumeric() || blank(c) } else { !self.printing || (0x20..0x7f).contains(&c) }
    }
    fn maps(&self, c: u8) -> u8 {
        if self.fold { c.to_ascii_uppercase() } else { c }
    }
    fn is_default(&self) -> bool {
        *self == How::default()
    }
    fn set(&mut self, c: u8) -> bool {
        match c {
            b'b' => { self.blanks = true; self.end_blanks = true }
            b'd' => self.dictionary = true, b'f' => self.fold = true, b'i' => self.printing = true, b'r' => self.reverse = true,
            b'n' | b'g' | b'h' | b'M' | b'R' | b'V' => { self.all |= 1 << KINDS.iter().position(|k| *k == c).unwrap(); self.kind = KINDS[self.all.trailing_zeros() as usize] }
            _ => return false,
        }
        true
    }
    /// Ends if there are letters that don't go together.
    fn check(&self) {
        let ignores = self.dictionary || self.printing;
        if (self.all & 15).count_ones() + (self.all > 15 || ignores) as u32 <= 1 { return }
        let has = |c: u8| match c { b'd' => self.dictionary, b'i' => self.printing && !self.dictionary, b'f' => self.fold, c => self.all >> KINDS.iter().position(|k| *k == c).unwrap() & 1 != 0 };
        die(2, format!("options '-{}' are incompatible", "dfghiMnRV".chars().filter(|c| has(*c as u8)).collect::<String>()))
    }
}

/// The kinds of comparisons; the first one that is set is used.
const KINDS: [u8; 6] = *b"nghMRV";

/// `-k 2.3,4.5n`: fields and characters from 0; the end is excluded.
#[derive(Clone, Copy, Default)]
struct Key { from: usize, from_char: usize, to: Option<(usize, usize)>, how: How, old: bool }

impl Key {
    fn of<'a>(&self, l: &'a [u8], sep: Option<u8>) -> &'a [u8] {
        let field = |n: usize| {
            let mut i = 0;
            for _ in 0..n {
                if i >= l.len() { return l.len() }
                match sep {
                    Some(s) => i = memchr(s, &l[i..]).map_or(l.len(), |p| i + p + 1),
                    None => {
                        while i < l.len() && blank(l[i]) { i += 1 }
                        while i < l.len() && !blank(l[i]) { i += 1 }
                    }
                }
            }
            i
        };
        let past = |mut i: usize, blanks: bool| { if blanks { while i < l.len() && blank(l[i]) { i += 1 } } i };
        let a = past(field(self.from), self.how.blanks).saturating_add(self.from_char).min(l.len());
        let b = match self.to {
            None => l.len(),
            // Up to the end of that field, without the separator.
            Some((f, 0)) => match sep {
                None => field(f + 1),
                Some(s) => {
                    let mut i = 0;
                    for k in 0..=f { i = memchr(s, &l[i..]).map_or(l.len(), |p| i + p); if i < l.len() && k < f { i += 1 } }
                    i
                }
            },
            Some((f, c)) => past(field(f), self.how.end_blanks).saturating_add(c).min(l.len()),
        };
        &l[a..b.max(a)]
    }
}

fn month(l: &[u8]) -> u8 {
    let l = skip_blanks(l);
    let m = l.get(..3).map(|m| m.to_ascii_uppercase()).unwrap_or_default();
    [b"JAN", b"FEB", b"MAR", b"APR", b"MAY", b"JUN", b"JUL", b"AUG", b"SEP", b"OCT", b"NOV", b"DEC"].iter().position(|n| n[..] == m).map_or(0, |i| i as u8 + 1)
}

/// As strtold reads it; None if there is no number.
fn float(l: &[u8]) -> Option<f64> {
    let c = cstr(l);
    let mut end = std::ptr::null_mut();
    let v = unsafe { libc::strtod(c.as_ptr(), &mut end) };
    if std::ptr::eq(end, c.as_ptr()) { None } else { Some(v) }
}

/// A decimal number in full: digits without zeros around them, and the power of ten in front of the first one.
fn exact(l: &[u8]) -> Option<(bool, i64, Vec<u8>)> {
    let l = &l[l.iter().position(|b| !b.is_ascii_whitespace())?..];
    let (neg, l) = match l[0] { b'-' => (true, &l[1..]), b'+' => (false, &l[1..]), _ => (false, l) };
    let whole = l.iter().take_while(|c| c.is_ascii_digit()).count();
    if l.get(..2).is_some_and(|x| x.eq_ignore_ascii_case(b"0x")) { return None }
    let part = if l.get(whole) == Some(&b'.') { l[whole + 1..].iter().take_while(|c| c.is_ascii_digit()).count() } else { 0 };
    if whole + part == 0 { return None }
    let mut d = l[..whole].to_vec();
    if part > 0 { d.extend_from_slice(&l[whole + 1..whole + 1 + part]) }
    let rest = &l[whole + (l.get(whole) == Some(&b'.')) as usize + part..];
    let mut power = whole as i64;
    if let [b'e' | b'E', e @ ..] = rest {
        let (minus, e) = match e { [b'-', e @ ..] => (true, e), [b'+', e @ ..] => (false, e), e => (false, e) };
        let n = parse(&e[..e.iter().take_while(|c| c.is_ascii_digit()).count()]).unwrap_or(0).min(1 << 40) as i64;
        power += if minus { -n } else { n };
    }
    let zeros = d.iter().take_while(|c| **c == b'0').count();
    d.drain(..zeros);
    while d.last() == Some(&b'0') { d.pop(); }
    Some(if d.is_empty() { (false, 0, d) } else { (neg, power - zeros as i64, d) })
}

/// What a double can't tell apart.
fn by_digits(a: &[u8], b: &[u8]) -> Ordering {
    let (Some(x), Some(y)) = (exact(a), exact(b)) else { return Equal };
    let sign = |n: &(bool, i64, Vec<u8>)| if n.2.is_empty() { 0 } else if n.0 { -1 } else { 1 };
    let o = sign(&x).cmp(&sign(&y));
    if o != Equal || x.2.is_empty() { return o }
    let o = x.1.cmp(&y.1).then_with(|| x.2.cmp(&y.2));
    if x.0 { o.reverse() } else { o }
}

fn unit(after: &[u8]) -> usize {
    after.first().and_then(|c| b"KMGTPEZYRQ".iter().position(|u| u == c || (*c == b'k' && *u == b'K'))).map_or(0, |i| i + 1)
}

fn scramble(b: &[u8], salt: u64) -> u64 {
    let mut h = salt ^ 0xcbf29ce484222325;
    for c in b { h = (h ^ *c as u64).wrapping_mul(0x100000001b3); h ^= h >> 29 }
    h = (h ^ (h >> 32)).wrapping_mul(0xd6e8feb86659fd93);
    h ^ (h >> 32)
}

/// A number that is smaller if `compare` finds the key less: it's worked out once for each line, and most comparisons end there. Equal ones
/// say nothing.
fn weight(k: &[u8], how: &How, salt: u64) -> u64 {
    if !how.whole() {
        let mut b = [0; 8];
        if how.kind == 0 { for (to, c) in b.iter_mut().zip(k.iter().filter(|c| how.keeps(**c))) { *to = how.maps(*c) } }
        return u64::from_be_bytes(b);
    }
    match how.kind {
        0 => start(k),
        b'n' | b'h' => {
            let ((neg, whole, part), after) = num(k);
            if whole.is_empty() && part.is_empty() { return 11 << 59 }
            let unit = if how.kind == b'h' { unit(after) as u64 + 1 } else { 1 };
            // How many digits are in front of the point, and the first six.
            let size = if whole.len() < 255 { (whole.len() as u64) << 51 | start(whole) >> 16 << 3 } else { 255 << 51 };
            if neg { (11 - unit) << 59 | (size ^ ((1 << 59) - 1)) } else { (11 + unit) << 59 | size }
        }
        b'g' => match float(k) {
            None => 0,
            Some(v) if v.is_nan() => 1,
            Some(v) => { let b = (v + 0.0).to_bits(); if b >> 63 == 1 { !b } else { b | 1 << 63 } }
        },
        b'M' => month(k) as u64,
        b'R' => scramble(k, salt),
        b'V' => version_start(k),
        _ => 0,
    }
}

fn compare(a: &[u8], b: &[u8], how: &How, salt: u64) -> Ordering {
    let keep = |c: &u8| how.keeps(*c);
    let map = |c: &u8| how.maps(*c);
    if how.kind != 0 && (how.dictionary || how.fold || how.printing) {
        let same = |l: &[u8]| l.iter().filter(|c| keep(c)).map(map).collect::<Vec<u8>>();
        return compare(&same(a), &same(b), &How { kind: how.kind, ..How::default() }, salt);
    }
    match how.kind {
        b'n' => by_num(&num(a).0, &num(b).0),
        b'h' => {
            let ((x, ra), (y, rb)) = (num(a), num(b));
            let zero = |n: &Num| n.1.is_empty() && n.2.is_empty();
            let sign = |n: &Num| if zero(n) { 0 } else if n.0 { -1 } else { 1 };
            let order = |n: &Num, r: &[u8]| sign(n) * unit(r) as i32;
            if sign(&x) != sign(&y) { return sign(&x).cmp(&sign(&y)) }
            order(&x, ra).cmp(&order(&y, rb)).then_with(|| by_num(&x, &y))
        }
        b'g' => match (float(a), float(b)) {
            (None, None) => Equal, (None, _) => Less, (_, None) => Greater,
            (Some(x), Some(y)) => x.partial_cmp(&y).map_or_else(|| y.is_nan().cmp(&x.is_nan()), |o| o.then_with(|| by_digits(a, b))),
        },
        b'M' => month(a).cmp(&month(b)),
        b'V' => version_order(a, b).then(Equal),
        b'R' => scramble(a, salt).cmp(&scramble(b, salt)).then_with(|| a.cmp(b)),
        _ if how.dictionary || how.fold || how.printing => a.iter().filter(|c| keep(c)).map(map).cmp(b.iter().filter(|c| keep(c)).map(map)),
        _ => a.cmp(b),
    }
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(16)
}

/// Sorts large amounts on all cores: parts first, then two of them into one at a time. Equal ones keep their order.
fn sort_all<T: Copy + Send + Sync>(v: &mut Vec<T>, less: &(impl Fn(&T, &T) -> Ordering + Sync)) {
    let cores = if v.len() < 20000 { 1 } else { cores() };
    if cores < 2 { return v.sort_by(#[inline(always)] |a, b| less(a, b)) }
    let mut size = v.len().div_ceil(cores.next_power_of_two());
    std::thread::scope(|s| for part in v.chunks_mut(size) { s.spawn(|| part.sort_by(#[inline(always)] |a, b| less(a, b))); });
    let mut other = v.clone();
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
                            for t in low { if k == b.len() || (i < a.len() && less(&a[i], &b[k]) != Greater) { *t = a[i]; i += 1 } else { *t = b[k]; k += 1 } }
                        });
                        let (mut i, mut k) = (a.len(), b.len());
                        for t in high.iter_mut().rev() { if i == 0 || (k > 0 && less(&a[i - 1], &b[k - 1]) != Greater) { k -= 1; *t = b[k] } else { i -= 1; *t = a[i] } }
                    });
                });
            }
        });
        std::mem::swap(v, &mut other);
        size *= 2;
    }
}

fn key(v: &'static [u8]) -> Key {
    let wrong = |why: &str| -> ! { die(2, [why.as_bytes(), b": invalid field specification ", &quote(v)].concat()) };
    let int = |i: &mut usize| {
        let from = *i;
        while v.get(*i).is_some_and(u8::is_ascii_digit) { *i += 1 }
        let place = || if from == 0 { "at field start".to_string() } else { format!("after '{}'", v[from - 1] as char) };
        match parse(&v[from..*i]) { Some(n) => n as usize, None => die(2, [format!("invalid number {}: invalid count at start of ", place()).as_bytes(), &quote(&v[from..])].concat()) }
    };
    let mut i = 0;
    let mut k = Key { from: int(&mut i), ..Key::default() };
    if k.from == 0 { wrong("field number is zero") }
    k.from -= 1;
    if v.get(i) == Some(&b'.') {
        i += 1;
        k.from_char = int(&mut i);
        if k.from_char == 0 { wrong("character offset is zero") }
        k.from_char -= 1;
    }
    while let Some(c) = v.get(i).filter(|c| **c != b',') { if *c == b'b' { k.how.blanks = true } else if !k.how.set(*c) { wrong("stray character in field spec") } i += 1 }
    if v.get(i) == Some(&b',') {
        i += 1;
        let f = int(&mut i);
        if f == 0 { wrong("field number is zero") }
        let mut c = 0;
        if v.get(i) == Some(&b'.') { i += 1; c = int(&mut i) }
        k.to = Some((f - 1, c));
        while let Some(c) = v.get(i) { if *c == b'b' { k.how.end_blanks = true } else if !k.how.set(*c) { wrong("stray character in field spec") } i += 1 }
    }
    k
}

/// The old way to name a key: `+1.2n -3`. None if it isn't one.
fn old_key(a: &'static [u8], z: Option<&'static [u8]>) -> Option<Key> {
    let int = |v: &[u8], i: &mut usize| { let from = *i; while v.get(*i).is_some_and(u8::is_ascii_digit) { *i += 1 } parse(&v[from..*i]).map(|n| n as usize) };
    let mut k = Key { old: true, ..Key::default() };
    let mut i = 1;
    k.from = int(a, &mut i)?;
    if a.get(i) == Some(&b'.') { i += 1; k.from_char = int(a, &mut i)? }
    for c in &a[i..] { if *c == b'b' { k.how.blanks = true } else if !k.how.set(*c) { return None } }
    if let Some(z) = z {
        let mut i = 1;
        let part = |i: &mut usize| { let from = *i; int(z, i).unwrap_or_else(|| die(2, [format!("invalid number after '{}': invalid count at start of ", z[from - 1] as char).as_bytes(), &quote(&z[from..])].concat())) };
        let (f, mut c) = (part(&mut i), 0);
        if z.get(i) == Some(&b'.') { i += 1; c = part(&mut i) }
        k.to = Some(if c == 0 && f > 0 { (f - 1, 0) } else { (f, c) });
        for c in &z[i..] { if *c == b'b' { k.how.end_blanks = true } else if !k.how.set(*c) { die(2, [b"stray character in field spec: invalid field specification ", &quote(z)[..]].concat()) } }
    }
    Some(k)
}

/// For `--debug`: what may not be meant like this. `once`: equal lines aren't compared as a whole; `only`: the key stands for the options.
fn warnings(keys: &[Key], all: &How, sep: Option<u8>, once: bool, only: bool) {
    let numeric = |h: &How| h.all & 7 != 0;
    let ignores = |h: &How| if h.dictionary { 2 } else { h.printing as u8 };
    let (mut rest, mut rest_ignores) = (*all, ignores(all));
    let (mut any, mut spans, mut general) = (false, false, false);
    for (n, k) in keys.iter().enumerate() {
        let n = n + 1;
        any |= numeric(&k.how);
        let from = if k.from == 0 && k.from_char == 0 { usize::MAX } else { k.from };
        let (to, to_char) = k.to.unwrap_or((usize::MAX, 0));
        if k.old {
            let (mut a, mut b) = (format!("+{}", k.from), format!("-k {}", k.from + 1));
            if k.to.is_some() { a += &format!(" -{}", to + 1); b += &format!(",{}", to + 1) }
            warn([&b"obsolescent key "[..], &quote(a.as_bytes()), b" used; consider ", &quote(b.as_bytes()), b" instead"].concat());
        }
        let empty = from != usize::MAX && to < from;
        if empty { warn(format!("key {n} has zero width and will be ignored")) }
        let h = &k.how;
        let skips = numeric(h) || h.all & 8 != 0;
        if !empty && !only && sep.is_none() && !(to == 0 && to_char != 0) && ((!h.blanks && !skips) || (!h.blanks && k.from_char > 0) || (!h.end_blanks && to_char > 0)) {
            warn(format!("leading blanks are significant in key {n}; consider also specifying 'b'"));
        }
        if !only && numeric(h) && (k.to.is_none() || k.from < to) {
            warn(format!("key {n} is numeric and spans multiple fields"));
            spans = true;
            general |= h.all & 2 != 0;
        }
        if rest_ignores == ignores(h) { rest_ignores = 0 }
        rest = How { blanks: rest.blanks && !h.blanks, end_blanks: rest.end_blanks && !h.end_blanks, fold: rest.fold && !h.fold, reverse: rest.reverse && !h.reverse, all: rest.all & !h.all, ..rest };
    }
    let mut said = false;
    if spans && let Some(s) = sep {
        let what = match s { b'.' => { said = true; "decimal point" } b'-' => "minus sign", b'+' if general => "plus sign", _ => "" };
        if !what.is_empty() { warn([b"field separator ", &quote(&[s])[..], format!(" is treated as a {what} in numbers").as_bytes()].concat()) }
    }
    if any && !said { warn([b"numbers use ", &quote(b".")[..], b" as a decimal point in this locale"].concat()) }
    let has = |c: char| match c {
        'b' => rest.blanks || rest.end_blanks, 'd' => rest_ignores == 2, 'i' => rest_ignores == 1, 'f' => rest.fold, 'r' => rest.reverse && once,
        c => rest.all >> KINDS.iter().position(|k| *k == c as u8).unwrap() & 1 != 0,
    };
    let left: String = "bdfghiMnRrV".chars().filter(|c| has(*c)).collect();
    if !left.is_empty() && !(left == "r" && keys.is_empty()) { warn(format!("option{} '-{left}' {} ignored", if left.len() > 1 { "s" } else { "" }, if left.len() > 1 { "are" } else { "is" })) }
    if rest.reverse && !once && !keys.is_empty() { warn("option '-r' only applies to last-resort comparison") }
}

/// How wide a text is on the screen, with one column for a tab.
fn wide(t: &[u8]) -> usize {
    unsafe extern "C" { fn wcwidth(c: i32) -> i32; }
    let (mut n, mut i) = (0, 0);
    while i < t.len() {
        let k = char_len(t, i);
        // A character that is cut off at the end counts once.
        if t[i] >= 0x80 && std::str::from_utf8(&t[i..]).is_err_and(|e| e.valid_up_to() == 0 && e.error_len().is_none()) { return n + 1 }
        n += match std::str::from_utf8(&t[i..i + k]).ok().and_then(|s| s.chars().next()) {
            Some(c) if k > 1 => { let w = unsafe { wcwidth(c as i32) }; if w < 0 { 1 } else { w as usize } }
            _ => (t[i] == b'\t' || t[i] >= 0x80 || (0x20..0x7f).contains(&t[i])) as usize,
        };
        i += k;
    }
    n
}

/// For `--debug`: the part of the line that a key compares, as a line below it.
fn underline(l: &[u8], k: Option<&Key>, sep: Option<u8>, out: &mut Out) {
    let mut part = k.map_or(l, |k| k.of(l, sep));
    if let Some(k) = k && (k.how.all & 15 != 0 || (k.how.blanks && k.from == 0 && k.from_char == 0)) {
        part = skip_blanks(part);
        let n = match k.how.kind {
            b'M' => if month(part) > 0 { 3 } else { 0 },
            b'g' => { let c = cstr(part); let mut end = std::ptr::null_mut(); unsafe { libc::strtod(c.as_ptr(), &mut end) }; end as usize - c.as_ptr() as usize }
            b'n' | b'h' => {
                let mut i = part.starts_with(b"-") as usize;
                let from = i;
                while part.get(i).is_some_and(u8::is_ascii_digit) { i += 1 }
                let mut any = i > from;
                if part.get(i) == Some(&b'.') { i += 1; while part.get(i).is_some_and(u8::is_ascii_digit) { i += 1; any = true } }
                if any { i + (k.how.kind == b'h' && unit(&part[i..]) > 0) as usize } else { 0 }
            }
            _ => part.len(),
        };
        part = &part[..n];
    }
    let at = part.as_ptr() as usize - l.as_ptr() as usize;
    out.put(&vec![b' '; wide(&l[..at])]);
    match wide(part) { 0 => out.put(b"^ no match for key\n"), n => { out.put(&vec![b'_'; n]); out.byte(b'\n') } }
}

pub fn sort(args: &[&'static [u8]]) -> i32 {
    let f = opts::read(args, "-+bcCdfghik:mMno:rRsS:t:T:uVy:z", &[("ignore-leading-blanks", 0, 'b' as i32), ("check", 2, L), ("compress-program", 1, L + 1), ("debug", 0, L + 2), ("dictionary-order", 0, 'd' as i32),
        ("ignore-case", 0, 'f' as i32), ("files0-from", 1, L + 3), ("general-numeric-sort", 0, 'g' as i32), ("ignore-nonprinting", 0, 'i' as i32), ("key", 1, 'k' as i32), ("merge", 0, 'm' as i32), ("month-sort", 0, 'M' as i32),
        ("numeric-sort", 0, 'n' as i32), ("human-numeric-sort", 0, 'h' as i32), ("version-sort", 0, 'V' as i32), ("random-sort", 0, 'R' as i32), ("random-source", 1, L + 4), ("sort", 1, L + 5), ("output", 1, 'o' as i32),
        ("reverse", 0, 'r' as i32), ("stable", 0, 's' as i32), ("batch-size", 1, L + 6), ("buffer-size", 1, 'S' as i32), ("field-separator", 1, 't' as i32), ("temporary-directory", 1, 'T' as i32), ("unique", 0, 'u' as i32),
        ("zero-terminated", 0, 'z' as i32), ("parallel", 1, L + 7)], 2);
    let (mut all, mut keys, mut check, mut unique, mut stable, mut sep, mut end, mut to, mut from, mut salt) = (How::default(), Vec::new(), None, false, false, None, b'\n', None, None, now().1 as u64 ^ std::process::id() as u64);
    let (mut merge, mut names, mut old, mut debug, mut room, mut folder, mut batch) = (false, Vec::new(), None, false, None, None, None);
    let mut opts = f.opts.peekable();
    while let Some((o, v)) = opts.next() {
        match o {
            1 => {
                let a = v.unwrap();
                old = if a.starts_with(b"+") { let z = opts.peek().filter(|n| n.0 == 2).and_then(|n| n.1); old_key(a, z) } else { None };
                match old { Some(k) => keys.push(k), None => names.push(a) }
            }
            2 => if old.is_none() { bad(2, format!("invalid option -- '{}'", v.unwrap()[1] as char)) },
            99 | 67 => { if check.is_some_and(|q| q != (o == 67)) { die(2, "options '-cC' are incompatible") } check = Some(o == 67) }
            107 => keys.push(key(v.unwrap())), 109 => merge = true, 84 => folder = folder.or(v), 121 => {}
            83 => room = room.max(Some(buffer_size(v.unwrap()))),
            o if o == L + 6 || o == L + 7 => {
                let (v, name, least) = (v.unwrap(), if o == L + 6 { "batch-size" } else { "parallel" }, if o == L + 6 { 2 } else { 1 });
                match parse(v) {
                    None => die(2, [format!("invalid --{name} argument ").as_bytes(), &quote(v)].concat()),
                    Some(n) if n >= least => if o == L + 6 { batch = Some(n as usize) },
                    _ if o == L + 7 => die(2, "number in parallel must be nonzero"),
                    _ => { warn([&b"invalid --batch-size argument "[..], &quote(v)].concat()); die(2, [&b"minimum --batch-size argument is "[..], &quote(b"2")].concat()) }
                }
            }
            111 => { if to.is_some_and(|t| Some(t) != v) { die(2, "multiple output files specified") } to = v }
            115 => stable = true, 117 => unique = true, 122 => end = 0,
            116 => {
                let v = v.unwrap();
                let s = match v { b"" => die(2, "empty tab"), b"\\0" => 0, [c] => *c, _ => die(2, [b"multi-character tab ", &quote(v)[..]].concat()) };
                if sep.is_some_and(|x| x != s) { die(2, "incompatible tabs") }
                sep = Some(s);
            }
            o if o == L => {
                let q = v.is_some_and(|v| opts::word("--check", v, &[("quiet", true), ("silent", true), ("diagnose-first", false)], 1));
                if check.is_some_and(|c| c != q) { die(2, "options '-cC' are incompatible") }
                check = Some(q);
            }
            o if o == L + 2 => debug = true,
            o if o == L + 3 => from = v,
            o if o == L + 4 => { let mut b = Vec::new(); if let Err(e) = input(v.unwrap()).and_then(|f| f.read(&mut b, 4096)) { die(2, [b"open failed: ", &quoted_if(v.unwrap())[..], b": ", error_text(e).as_bytes()].concat()) } salt = scramble(&b, 1) }
            o if o == L + 5 => { all.set(opts::word("--sort", v.unwrap(), &[("general-numeric", b'g'), ("human-numeric", b'h'), ("month", b'M'), ("numeric", b'n'), ("random", b'R'), ("version", b'V')], 1)); }
            o if o < 256 => { all.set(o as u8); }
            _ => {}
        }
    }
    // A key without letters of its own takes the ones for all.
    for k in &mut keys { if k.how.is_default() { k.how = all } }
    let only = keys.is_empty();
    if only && !(How { reverse: false, ..all }).is_default() { keys.push(Key { how: all, ..Key::default() }) }
    names.extend(f.rest);
    let names = match from {
        Some(v) => {
            if let Some(x) = names.first() { bad(2, [b"extra operand ", &quoted(x)[..], b"\nfile operands cannot be combined with --files0-from"].concat()) }
            let n = names_from(v, 2);
            if n.is_empty() { die(2, [b"no input from ", &quoted(v)[..]].concat()) }
            n
        }
        None => if names.is_empty() { vec![&b"-"[..]] } else { names },
    };
    for k in &keys { k.how.check() }
    if check.is_some() && names.len() > 1 { die(2, [b"extra operand ", &quoted(names[1])[..], format!(" not allowed with -{}", if check == Some(true) { 'C' } else { 'c' }).as_bytes()].concat()) }
    if let Some(q) = check && to.is_some() { die(2, format!("options '-{}o' are incompatible", if q { 'C' } else { 'c' })) }
    if debug {
        if check.is_some() || to.is_some() { die(2, format!("options '-{} --debug' are incompatible", match check { Some(true) => 'C', Some(false) => 'c', None => 'o' })) }
        if ["LC_ALL", "LC_COLLATE", "LANG"].iter().find_map(|n| var(n)).is_some_and(|v| !installed(v)) { warn("failed to set locale") }
        warn("text ordering performed using simple byte comparison");
        warnings(&keys, &all, sep, unique || stable, only);
    }
    let reverse = all.reverse;
    if check.is_none() {
        for n in names.iter().filter(|n| **n != b"-") {
            if unsafe { libc::faccessat(libc::AT_FDCWD, cstr(n).as_ptr(), libc::R_OK, libc::AT_EACCESS) } != 0 { die(2, [b"cannot read: ", &quoted_if(n)[..], b": ", error_text(errno()).as_bytes()].concat()) }
        }
    }
    // The file for the result is there from the beginning, but may be one of those to read.
    let to = to.map(|o| {
        let fd = unsafe { libc::open(cstr(o).as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_CLOEXEC, 0o666) };
        if fd < 0 { die(2, [b"open failed: ", &quoted_if(o)[..], b": ", error_text(errno()).as_bytes()].concat()) }
        fd
    });
    // After the first one.
    let by_keys = |a: &[u8], b: &[u8]| {
        for k in &keys[1..] {
            let o = compare(k.of(a, sep), k.of(b, sep), &k.how, salt);
            if o != Equal { return if k.how.reverse { o.reverse() } else { o } }
        }
        Equal
    };
    let last = |a: &[u8], b: &[u8]| if unique || stable { Equal } else if reverse { b.cmp(a) } else { a.cmp(b) };
    let show = |out: &mut Out, l: &[u8]| {
        if !debug { out.put(l); return out.byte(end) }
        out.put(&l.iter().map(|b| if *b == b'\t' { b'>' } else { *b }).collect::<Vec<_>>());
        out.byte(b'\n');
        for k in &keys { underline(l, Some(k), sep, out) }
        if keys.is_empty() || !(unique || stable) { underline(l, None, sep, out) }
    };
    let disk = Disk { end, unique, memory: room.unwrap_or(usize::MAX), batch, folder, sources: Vec::new() };
    let job = Job { names, check, merge, to, plain: keys.is_empty(), disk };
    match &keys[..] {
        [] => job.run(|l, skip| start(&l[skip..]), #[inline(always)] |a, b| if reverse { b.cmp(a) } else { a.cmp(b) }, show),
        [k] if k.how.kind == b'n' => job.run(|l, _| num(k.of(l, sep)).0, #[inline(always)] |a, b| if k.how.reverse { by_num(&b.0, &a.0) } else { by_num(&a.0, &b.0) }.then_with(|| last(a.1, b.1)), show),
        [first, ..] => {
            let (bytes, months) = (first.how.kind == 0 && first.how.whole(), first.how.kind == b'M' && first.how.whole());
            job.run(|l, _| { let k = first.of(l, sep); (weight(k, &first.how, salt), k) }, #[inline(always)] |a, b| {
                let ((x, k), (y, m)) = (a.0, b.0);
                let o = x.cmp(&y).then_with(|| if months || (bytes && k.len() <= 8 && k.len() == m.len()) { Equal } else if bytes { k.cmp(m) } else { compare(k, m, &first.how, salt) });
                // Which of two lines comes first can't be foreseen, so there should be no jump for it. That's also why the closures
                // given to sort are to be inlined: a call for each comparison took up to a quarter of the time.
                if o != Equal { return std::hint::select_unpredictable(first.how.reverse, o.reverse(), o) }
                if keys.len() > 1 { by_keys(a.1, b.1) } else { Equal }.then_with(|| last(a.1, b.1))
            }, show)
        }
    }
}

/// -S as GNU's sort reads it: a number of kilobytes, or with `b` of bytes, with `%` of hundredths of the memory, or with another unit.
fn buffer_size(v: &[u8]) -> usize {
    let bad = |why: &str, after: &str| -> ! { die(2, [why.as_bytes(), &quote(v)[..], after.as_bytes()].concat()) };
    let s = v.trim_ascii_start();
    let s = s.strip_prefix(b"+").unwrap_or(s);
    let (n, unit) = s.split_at(s.iter().take_while(|c| c.is_ascii_digit()).count());
    let Some(n) = parse(n).map(|n| n as u128) else { bad("invalid -S argument ", "") };
    let bytes = match unit {
        b"" => n << 10,
        b"b" => n,
        b"%" => unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) as u128 * libc::sysconf(libc::_SC_PAGESIZE) as u128 / 100 * n },
        [c] => match b"KMGTPEZYRQ".iter().position(|u| u == c || (*u == c.to_ascii_uppercase() && b"kmgt".contains(c))) {
            Some(p) => n.saturating_mul(1 << (10 * (p + 1))),
            None => bad("invalid suffix in -S argument ", ""),
        },
        _ => bad("invalid suffix in -S argument ", ""),
    };
    usize::try_from(bytes).unwrap_or_else(|_| bad("-S argument ", " too large"))
}

/// What is to do with which files; `to` is open already, `plain`: whole lines are compared, as bytes.
struct Job { names: Vec<&'static [u8]>, check: Option<bool>, merge: bool, to: Option<i32>, plain: bool, disk: Disk }

impl Job {
    /// `key` is what is compared of a line; it may leave out as many bytes as all lines have in common. With -u and -s, `order` finds lines
    /// equal that only differ in the rest.
    fn run<K: Copy + Send + Sync>(mut self, key: impl Fn(&'static [u8], usize) -> K + Sync, order: impl Fn(&Entry<K>, &Entry<K>) -> Ordering + Sync, show: impl Fn(&mut Out, &[u8])) -> i32 {
        let end = self.disk.end;
        if let Some(quiet) = self.check {
            let (mut lines, mut before, mut n) = (Source::file(self.names[0]), None, 0u64);
            while let Some(l) = lines.next(end, BLOCK, true) {
                n += 1;
                let this = (key(l, 0), l);
                if before.is_some_and(|b| { let o = order(&b, &this); o == Greater || (self.disk.unique && o == Equal) }) {
                    if !quiet { say(&[prog(), b": ", &quoted_if(self.names[0]), format!(":{n}: disorder: ").as_bytes(), l, &[end]].concat()) }
                    return 1;
                }
                before = Some(this);
            }
            return 0;
        }
        // Not before all is read that the file for the result may be one of.
        let result = || {
            let Some(fd) = self.to else { return Out::new(2) };
            unsafe { libc::ftruncate(fd, 0) };
            Out::to(fd, 2)
        };
        let mut common: Option<Vec<u8>> = None;
        if self.merge {
            if self.names.len() > 16 { self.disk.memory = self.disk.memory.min(free_memory()) }
            self.disk.memory = self.disk.memory.min(1 << 30);
            let out = self.to.and_then(|fd| stat_of(fd).ok()).map(|s| (s.st_dev, s.st_ino));
            for name in &self.names {
                let mut s = Source::file(name);
                let of = if *name == b"-" { stat_of(0).ok() } else { let mut s = unsafe { std::mem::zeroed() }; (unsafe { libc::stat(cstr(name).as_ptr(), &mut s) } == 0).then_some(s) };
                if out.is_some() && of.map(|s| (s.st_dev, s.st_ino)) == out {
                    s = self.disk.write(&self.disk.file(), |put| while let Some(l) = s.next(end, BLOCK, false) { put(l) });
                }
                self.disk.sources.push(s);
            }
        } else {
            let sorted = |text: &[u8], lines: usize, common: &mut Option<Vec<u8>>| {
                let skip = if self.plain { let c = start_of_all(text, end); *common = Some(both(common.as_deref().unwrap_or(c), c).to_vec()); c.len() } else { 0 };
                let mut v: Vec<Entry<K>> = Vec::with_capacity(lines);
                v.extend(Lines(forever(text), end).map(|l| (key(l, skip), l)));
                if self.plain && v.len() < 20000 { v.sort_unstable_by(#[inline(always)] |a, b| order(a, b)) } else { sort_all(&mut v, &order) }
                if self.disk.unique { v.dedup_by(|b, a| order(a, b) == Equal) }
                v
            };
            // What sorting takes for a line besides its text: its entry, and room to move entries. Asking for the cores takes longer than sorting little.
            let most = std::mem::size_of::<Entry<K>>() * 2;
            let entry = LazyCell::new(|| if cores() > 1 { most } else { most / 4 * 3 });
            let (mut text, mut file, mut asked) = (Vec::new(), None, false);
            // Up to where the lines are counted, and how many there are.
            let (mut seen, mut lines, mut held) = (0, 0, Held::default());
            for name in &self.names {
                let f = input(name).unwrap_or_else(|e| die(2, [b"open failed: ", &quoted_if(name)[..], b": ", error_text(e).as_bytes()].concat()));
                let mut step = if f.regular { f.size as usize + 1 } else { 1 << 16 }.clamp(4096, 1 << 26);
                loop {
                    // Little is sorted before the system has said how much is free.
                    if !asked && text.len() + step > BLOCK { self.disk.memory = self.disk.memory.min(free_memory()); asked = true }
                    let memory = self.disk.memory;
                    match f.read(&mut text, step.min((memory / 4).max(4096))) {
                        Err(e) => die(2, [b"read failed: ", &quoted_if(name)[..], b": ", error_text(e).as_bytes()].concat()),
                        Ok(0) => break,
                        Ok(_) => step = step.clamp(1 << 16, 1 << 20),
                    }
                    if text.len().saturating_mul(1 + most) <= memory { continue }
                    lines += memchr_iter(end, &text[seen..]).count();
                    seen = text.len();
                    while lines > 0 && text.len() + lines * *entry > memory {
                        // As many lines as fit, and at least one.
                        let (mut cut, mut n) = (0, 0);
                        for p in memchr_iter(end, &text) {
                            if n > 0 && p + 1 + (n + 1) * *entry > memory { break }
                            (cut, n) = (p + 1, n + 1);
                        }
                        let v = sorted(&text[..cut], n, &mut common);
                        let run = self.disk.write(file.get_or_insert_with(|| self.disk.file()), |put| for (_, l) in &v { put(l) });
                        self.disk.sources.push(run);
                        text.drain(..cut);
                        (seen, lines) = (text.len(), lines - n);
                    }
                    if lines == 0 { held.grow(text.len()) }
                }
                if text.last().is_some_and(|b| *b != end) { text.push(end) }
            }
            if file.is_none() || !text.is_empty() {
                let v = sorted(&text, lines, &mut common);
                let Some(file) = file else {
                    let mut out = result();
                    for (_, l) in &v { show(&mut out, l) }
                    out.flush();
                    return 0;
                };
                let run = self.disk.write(&file, |put| for (_, l) in &v { put(l) });
                self.disk.sources.push(run);
            }
        }
        let skip = common.map_or(0, |c| c.len());
        self.disk.prepare(&|l| key(l, skip), &order);
        let mut out = result();
        let sources = std::mem::take(&mut self.disk.sources);
        self.disk.merge(sources, &|l| key(l, skip), &order, &mut |l| show(&mut out, l));
        out.flush();
        0
    }
}

fn both<'a>(a: &'a [u8], b: &[u8]) -> &'a [u8] {
    &a[..a.iter().zip(b).position(|(a, b)| a != b).unwrap_or(a.len().min(b.len()))]
}

/// What all lines start with: it doesn't decide anything. Not more than some bytes of it, as a single line starts with all of itself.
fn start_of_all(text: &[u8], end: u8) -> &[u8] {
    let mut same = Lines(text, end).next().unwrap_or(b"");
    same = &same[..same.len().min(1 << 10)];
    for l in Lines(text, end) {
        if !l.starts_with(same) { same = both(same, l) }
        if same.is_empty() { break }
    }
    same
}
