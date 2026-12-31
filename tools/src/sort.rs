use crate::opts::{self, L, bad};
use crate::small::Lines;
use crate::util::*;
use memchr::{memchr, memchr_iter};
use std::cmp::Ordering::{self, *};
use std::sync::OnceLock;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Relaxed;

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

fn compare(a: &[u8], b: &[u8], how: &How, salt: u64) -> Ordering {
    let keep = |c: &u8| if how.dictionary { c.is_ascii_alphanumeric() || blank(*c) } else { !how.printing || (0x20..0x7f).contains(c) };
    let map = |c: &u8| if how.fold { c.to_ascii_uppercase() } else { *c };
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

/// Sorts large amounts on all cores: parts first, then two of them into one at a time. Equal ones keep their order.
fn sort_all<T: Copy + Send + Sync>(v: &mut Vec<T>, less: &(impl Fn(&T, &T) -> Ordering + Sync)) {
    let cores = match PARALLEL.load(Relaxed) { 0 => std::thread::available_parallelism().map_or(1, |n| n.get()), n => n }.min(16);
    if v.len() < 20000 || cores < 2 { return v.sort_by(less) }
    let mut size = v.len().div_ceil(cores.next_power_of_two());
    std::thread::scope(|s| for part in v.chunks_mut(size) { s.spawn(|| part.sort_by(less)); });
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

/// The orders of one sort: keys with their options, the field separator, the salt of -R, and whether equal lines are kept apart.
/// Every way of sorting here uses these, so that they all give the same order.
struct Order<'a> { keys: &'a [Key], sep: Option<u8>, salt: u64, reverse: bool, unique: bool, stable: bool }

impl Order<'_> {
    /// By the keys only.
    fn key(&self, a: &[u8], b: &[u8]) -> Ordering {
        for k in self.keys {
            let o = compare(k.of(a, self.sep), k.of(b, self.sep), &k.how, self.salt);
            if o != Equal { return if k.how.reverse { o.reverse() } else { o } }
        }
        Equal
    }
    /// Whether the last resort, the whole line, is compared at all.
    fn last(&self, a: &[u8], b: &[u8]) -> Ordering {
        if self.unique || self.stable { Equal } else if self.reverse { b.cmp(a) } else { a.cmp(b) }
    }
    /// The full order of two lines.
    fn full(&self, a: &[u8], b: &[u8]) -> Ordering {
        if self.keys.is_empty() { return if self.reverse { b.cmp(a) } else { a.cmp(b) } }
        self.key(a, b).then_with(|| self.last(a, b))
    }
    /// Whether `-u` takes two lines for the same one.
    fn same(&self, a: &[u8], b: &[u8]) -> bool {
        if self.keys.is_empty() { a == b } else { self.key(a, b) == Equal }
    }
}

/// Bytes per line beyond its text: the index of (key, line) pairs, which sort_all copies once while it sorts.
const PER_LINE: u64 = 128;

/// How many sorted runs one merge takes at once, unless --batch-size says otherwise: as GNU's.
const FAN_IN: usize = 16;

/// Threads given by --parallel; 0 for as many as there are cores.
static PARALLEL: AtomicUsize = AtomicUsize::new(0);
/// The -T names as given, and the directories worked out from them on first use: a run that never spills never asks.
static GIVEN: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
static DIRS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
fn dirs() -> &'static [Vec<u8>] {
    DIRS.get_or_init(|| temp_dirs(GIVEN.get().map_or(&[][..], |g| &g[..])))
}

/// Fills the index of a text, growing it as it needs. False, with nothing emitted, if the text and the index would be more than
/// `lim` bytes: the index takes its capacity, and `sort_all` copies the lines of it once more, so that is counted twice.
fn fill<T>(v: &mut Vec<T>, lines: impl Iterator<Item = T>, text: u64, lim: u64) -> bool {
    let entry = std::mem::size_of::<T>() as u64;
    let fits = |cap: usize, len: usize| text + (cap as u64 + len as u64) * entry <= lim;
    for x in lines {
        if v.len() == v.capacity() {
            let cap = (v.capacity() * 2).max(16);
            if !fits(cap, v.len()) { return false }
            v.reserve_exact(cap - v.len());
        }
        v.push(x);
    }
    fits(v.capacity(), v.len())
}

/// Sorts `text` and calls `emit` for each line in order; with -u, each once. Nothing is emitted, and false returned, if the text
/// and its index would be more than `lim` bytes: the caller then sorts the lines in parts.
fn sorted<F: FnMut(&[u8])>(text: &[u8], end: u8, o: &Order, lim: u64, emit: &mut F) -> bool {
    let (lines, base) = (Lines(text, end), text.len() as u64);
    match o.keys {
        [] => {
            // What all lines start with doesn't decide anything.
            let mut same = Lines(text, end).next().unwrap_or(b"");
            for l in Lines(text, end) {
                if !l.starts_with(same) { same = &same[..same.iter().zip(l).position(|(a, b)| a != b).unwrap_or(l.len().min(same.len()))] }
                if same.is_empty() { break }
            }
            let skip = same.len();
            let mut v: Vec<(u64, &[u8])> = Vec::new();
            if !fill(&mut v, lines.map(|l| (start(&l[skip..]), l)), base, lim) { return false }
            if v.len() < 20000 { v.sort_unstable() } else { sort_all(&mut v, &|a, b| a.cmp(b)) }
            if o.unique { v.dedup_by(|a, b| a.1 == b.1) }
            if o.reverse { for (_, l) in v.iter().rev() { emit(l) } } else { for (_, l) in &v { emit(l) } }
        }
        [k] if k.how.kind == b'n' => {
            let mut v: Vec<(Num, &[u8])> = Vec::new();
            if !fill(&mut v, lines.map(|l| (num(k.of(l, o.sep)).0, l)), base, lim) { return false }
            sort_all(&mut v, &|a, b| if k.how.reverse { by_num(&b.0, &a.0) } else { by_num(&a.0, &b.0) }.then_with(|| o.last(a.1, b.1)));
            if o.unique { v.dedup_by(|b, a| by_num(&a.0, &b.0).is_eq()) }
            for (_, l) in v { emit(l) }
        }
        [first, ..] => {
            let mut v: Vec<(&[u8], &[u8])> = Vec::new();
            if !fill(&mut v, lines.map(|l| (first.of(l, o.sep), l)), base, lim) { return false }
            let order = |a: &(&[u8], &[u8]), b: &(&[u8], &[u8])| {
                let x = compare(a.0, b.0, &first.how, o.salt);
                if x != Equal { return if first.how.reverse { x.reverse() } else { x } }
                if o.keys.len() > 1 { o.key(a.1, b.1) } else { Equal }
            };
            sort_all(&mut v, &|a, b| order(a, b).then_with(|| o.last(a.1, b.1)));
            if o.unique { v.dedup_by(|b, a| order(a, b).is_eq()) }
            for (_, l) in v { emit(l) }
        }
    }
    true
}

/// What /proc/meminfo says for `key`, in bytes.
fn meminfo(key: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let v = text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?;
    v.trim().strip_suffix(" kB")?.parse::<u64>().ok().map(|k| k * 1024)
}

/// What a sort may hold in memory: half of what is available, and no more than the cgroup leaves, which is its limit less what the
/// process holds (page cache is given back when it is needed, so it doesn't count).
fn memory_budget() -> u64 {
    let mut free = meminfo("MemAvailable").or_else(|| meminfo("MemFree")).unwrap_or(1 << 30);
    if let Some(dir) = own_cgroup() {
        let read = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).ok()?.trim().parse::<u64>().ok();
        let anon = std::fs::read_to_string(format!("{dir}/memory.stat")).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("anon ")?.trim().parse::<u64>().ok()));
        if let (Some(max), Some(used)) = (read("memory.max"), anon.or_else(|| read("memory.current"))) { free = free.min(max.saturating_sub(used)) }
    }
    free / 2
}

/// The directory of the cgroup (version 2) this process is in.
fn own_cgroup() -> Option<String> {
    let text = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let path = text.lines().find_map(|l| l.strip_prefix("0::"))?;
    Some(format!("/sys/fs/cgroup{}", path.trim_end_matches('/')))
}

/// The smallest budget, which -S and the memory budget are raised to. Below it, runs are so short that merging them costs more than
/// the memory saves: on a 35 MB file, 1 MB runs took 159 ms, 4 MB runs 132 ms, 8 MB runs 115 ms and 16 MB runs 78 ms (in memory: 30 ms).
/// The test budget (SORT_TEST_BUDGET) is not raised.
const MIN_BUDGET: u64 = 16 << 20;

/// -S as GNU's sort reads it: a number, then nothing (kibibytes), `b` (bytes), `%` (a share of all the memory), or one of
/// k m g t, or K M G T P E Z Y R Q (powers of 1024). A value that doesn't fit in 64 bits is too large, as GNU has it.
fn buffer_size(v: &[u8]) -> Result<u64, Vec<u8>> {
    let mut s = v;
    while let [c, rest @ ..] = s { if c.is_ascii_whitespace() { s = rest } else { break } }
    if let [b'+', rest @ ..] = s { s = rest }
    let (digits, unit) = s.split_at(s.iter().take_while(|c| c.is_ascii_digit()).count());
    let invalid = || [b"invalid -S argument ", &quote(v)[..]].concat();
    if digits.is_empty() { return Err(invalid()) }
    let n = digits.iter().fold(0u128, |n, d| (n * 10 + (d - b'0') as u128).min(1 << 65));
    let power = match unit {
        b"%" => return Ok((meminfo("MemTotal").unwrap_or(1 << 30) / 100).saturating_mul(n.min(u64::MAX as u128) as u64)),
        b"" => 1,
        b"b" => return Ok(n.min(u64::MAX as u128) as u64),
        [c] => match c { b'k' | b'K' => 1, b'm' | b'M' => 2, b'g' | b'G' => 3, b't' | b'T' => 4, b'P' => 5, b'E' => 6, b'Z' => 7, b'Y' => 8, b'R' => 9, b'Q' => 10, _ => return Err(
            [b"invalid suffix in -S argument ", &quote(v)[..]].concat()) },
        _ => return Err(invalid()),
    };
    match n.checked_mul(1 << (10 * power)).filter(|b| *b <= u64::MAX as u128) {
        Some(b) => Ok(b as u64),
        None => Err([b"-S argument ", &quote(v)[..], b" too large"].concat()),
    }
}

const TMPFS: i64 = 0x0102_1994;

/// O_TMPFILE, which the libc crate doesn't name: the bit of a directory, and O_DIRECTORY (its value differs by architecture).
const O_TMPFILE: i32 = 0o20000000 | libc::O_DIRECTORY;

fn in_memory(dir: &[u8]) -> bool {
    let mut s = unsafe { std::mem::zeroed::<libc::statfs>() };
    unsafe { libc::statfs(cstr(dir).as_ptr(), &mut s) == 0 && s.f_type as i64 == TMPFS }
}

/// Where the runs go: the directories of -T (as GNU's, a colon is part of a name), else TMPDIR, else /tmp, or /var/tmp where /tmp
/// is in memory, as there the runs would take the memory that they are meant to spare.
fn temp_dirs(given: &[&'static [u8]]) -> Vec<Vec<u8>> {
    let mut dirs: Vec<Vec<u8>> = given.iter().filter(|d| !d.is_empty()).map(|d| d.to_vec()).collect();
    if dirs.is_empty() {
        let d: &[u8] = match var("TMPDIR") { Some(d) if !d.is_empty() => d, _ => if in_memory(b"/tmp") { &b"/var/tmp"[..] } else { &b"/tmp"[..] } };
        dirs.push(d.to_vec());
    }
    dirs
}

/// A new file in `dir` that nobody else can open; it is gone once closed, or when the process ends, whatever happens.
fn temp_file(dir: &[u8]) -> In {
    let fd = unsafe { libc::open(cstr(dir).as_ptr(), O_TMPFILE | libc::O_RDWR | libc::O_CLOEXEC, 0o600) };
    if fd < 0 { die(2, [b"cannot create temporary file in ", &quoted(dir)[..], b": ", error_text(errno()).as_bytes()].concat()) }
    In { fd, regular: true, dir: false, size: 0, ino: (0, 0) }
}

/// A run as it is made: the lines with their ends, in a temporary file.
struct Spill { f: In, dir: Vec<u8>, buf: Vec<u8> }

impl Spill {
    fn new(dir: &[u8]) -> Spill { Spill { f: temp_file(dir), dir: dir.to_vec(), buf: Vec::with_capacity(1 << 16) } }
    fn put(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
        if self.buf.len() >= 1 << 16 { self.flush() }
    }
    fn flush(&mut self) {
        if let Err(e) = write_all(self.f.fd, &self.buf) { die(2, [b"write failed: temporary file in ", &quoted(&self.dir)[..], b": ", error_text(e).as_bytes()].concat()) }
        self.buf.clear();
    }
    /// The run, ready to be read from the start.
    fn done(mut self) -> In {
        self.flush();
        self.f.seek(0, libc::SEEK_SET);
        self.f
    }
}

/// Opens an input; `-` is standard input.
fn open_or_die(name: &'static [u8]) -> In {
    input(name).unwrap_or_else(|e| die(2, [b"open failed: ", &quoted_if(name)[..], b": ", error_text(e).as_bytes()].concat()))
}

/// A sorted input read a line at a time: a run, or a file for --merge, which is opened when its first line is needed.
struct Reader { f: Option<In>, name: &'static [u8], end: u8, buf: Vec<u8>, at: usize, done: bool }

impl Reader {
    fn run(f: In, end: u8) -> Reader { Reader { f: Some(f), name: b"temporary file", end, buf: Vec::new(), at: 0, done: false } }
    fn file(name: &'static [u8], end: u8) -> Reader { Reader { f: None, name, end, buf: Vec::new(), at: 0, done: false } }
    /// The next line into `line`, without its end; false at the end. A last line without one is still a line.
    fn next(&mut self, line: &mut Vec<u8>) -> bool {
        line.clear();
        loop {
            if let Some(p) = memchr(self.end, &self.buf[self.at..]) {
                line.extend_from_slice(&self.buf[self.at..self.at + p]);
                self.at += p + 1;
                return true;
            }
            line.extend_from_slice(&self.buf[self.at..]);
            self.buf.clear();
            self.at = 0;
            if self.done { return !line.is_empty() }
            let name = self.name;
            let f = self.f.get_or_insert_with(|| open_or_die(name));
            match f.read(&mut self.buf, 1 << 15) {
                Ok(0) => self.done = true,
                Ok(_) => {}
                Err(e) => die(2, [b"read failed: ", &quoted_if(self.name)[..], b": ", error_text(e).as_bytes()].concat()),
            }
        }
    }
}

/// The number of a line's key when the sort is by one plain numeric key, as the sort of a text has it: parsed once for each line
/// that becomes the head of a merge, not for each comparison.
type HeadNum = Option<(bool, Vec<u8>, Vec<u8>)>;

fn head_num(o: &Order, l: &[u8]) -> HeadNum {
    match o.keys {
        [k] if k.how.kind == b'n' && !(k.how.dictionary || k.how.fold || k.how.printing) => {
            let (n, _) = num(k.of(l, o.sep));
            Some((n.0, n.1.to_vec(), n.2.to_vec()))
        }
        _ => None,
    }
}

/// The order of two heads: as `o.full`, with the numbers already there.
fn cmp_heads(a: &Source, b: &Source, o: &Order) -> Ordering {
    match (&a.num, &b.num) {
        (Some(x), Some(y)) => {
            let (x, y): (Num, Num) = ((x.0, &x.1[..], &x.2[..]), (y.0, &y.1[..], &y.2[..]));
            let c = if o.keys[0].how.reverse { by_num(&y, &x) } else { by_num(&x, &y) };
            c.then_with(|| o.last(&a.head, &b.head))
        }
        _ => o.full(&a.head, &b.head),
    }
}

/// A reader with the line it has ready.
struct Source { r: Reader, head: Vec<u8>, live: bool, num: HeadNum }

impl Source {
    fn new(mut r: Reader, o: &Order) -> Source {
        let mut head = Vec::new();
        let live = r.next(&mut head);
        let num = if live { head_num(o, &head) } else { None };
        Source { r, head, live, num }
    }
}

/// Writes the lines of all sources in order, the least first. Of equal lines, the one of the earlier source comes first, so that
/// -u keeps the first of equal lines, and -s keeps the input's order.
fn merge_sources(srcs: &mut [Source], o: &Order, out: &mut impl FnMut(&[u8])) {
    let (mut prev, mut have) = (Vec::new(), false);
    loop {
        let mut best: Option<usize> = None;
        for i in 0..srcs.len() {
            if srcs[i].live && best.is_none_or(|b| cmp_heads(&srcs[i], &srcs[b], o) == Less) { best = Some(i) }
        }
        let Some(b) = best else { return };
        let s = &mut srcs[b];
        if !(o.unique && have && o.same(&prev, &s.head)) {
            out(&s.head);
            if o.unique { prev.clone_from(&s.head); have = true }
        }
        s.live = s.r.next(&mut s.head);
        s.num = if s.live { head_num(o, &s.head) } else { None };
    }
}

/// Merges a group of readers, in their order, into one run in a temporary file of `dir`.
fn merge_group(group: Vec<Reader>, o: &Order, dir: &[u8], end: u8) -> Reader {
    let mut srcs: Vec<Source> = group.into_iter().map(|r| Source::new(r, o)).collect();
    let mut sp = Spill::new(dir);
    merge_sources(&mut srcs, o, &mut |l| { sp.put(l); sp.put(&[end]) });
    Reader::run(sp.done(), end)
}

/// Merges the inputs, `fan` at a time into new runs until one merge can write the output. Inputs stay in their order.
fn merge_all(mut inputs: Vec<Reader>, fan: usize, dirs: &[Vec<u8>], o: &Order, end: u8, out: &mut impl FnMut(&[u8])) {
    let mut turn = 0;
    while inputs.len() > fan {
        let mut next = Vec::new();
        while !inputs.is_empty() {
            let group: Vec<Reader> = inputs.drain(..fan.min(inputs.len())).collect();
            next.push(merge_group(group, o, &dirs[turn % dirs.len()], end));
            turn += 1;
        }
        inputs = next;
    }
    merge_sources(&mut inputs.into_iter().map(|r| Source::new(r, o)).collect::<Vec<_>>(), o, out);
}

/// The runs as they are made. A level holds fewer than `fan` runs; when it is full, its runs merge into one run of the next level.
/// So few runs are open at once, and merging takes about log(runs) passes. Older runs are in higher levels, and the input's order
/// of the runs is kept, which the ties of the merge depend on.
struct Pile<'a> { levels: Vec<Vec<Reader>>, fan: usize, o: &'a Order<'a>, end: u8, turn: usize }

impl<'a> Pile<'a> {
    fn new(o: &'a Order<'a>, fan: usize, end: u8) -> Pile<'a> {
        Pile { levels: vec![Vec::new()], fan: fan.max(2), o, end, turn: 0 }
    }
    /// The folder of the next run: the folders of -T take turns, so that runs are spread over them.
    fn dir(&mut self) -> &'static [u8] {
        let dirs = dirs();
        self.turn += 1;
        &dirs[(self.turn - 1) % dirs.len()]
    }
    /// Sorts `text`, which ends with an end, into runs, in parts of complete lines whose text and index are no more than `lim`
    /// (a single longer line is a part of its own).
    fn spill_text(&mut self, text: &[u8], lim: u64) {
        let end = self.end;
        let mut start = 0;
        while start < text.len() {
            let (mut count, mut cut) = (0u64, text.len());
            for p in memchr_iter(end, &text[start..]) {
                let line_end = start + p + 1;
                if count > 0 && (line_end - start) as u64 + (count + 1) * PER_LINE > lim { break }
                count += 1;
                cut = line_end;
            }
            let mut sp = Spill::new(self.dir());
            sorted(&text[start..cut], end, self.o, u64::MAX, &mut |l| { sp.put(l); sp.put(&[end]) });
            let run = Reader::run(sp.done(), end);
            self.push(run);
            start = cut;
        }
    }
    fn push(&mut self, r: Reader) {
        self.levels[0].push(r);
        let mut l = 0;
        while self.levels[l].len() >= self.fan {
            let group = std::mem::take(&mut self.levels[l]);
            let merged = merge_group(group, self.o, self.dir(), self.end);
            if self.levels.len() == l + 1 { self.levels.push(Vec::new()) }
            self.levels[l + 1].push(merged);
            l += 1;
        }
    }
    /// All the runs, the oldest first.
    fn finish(self) -> Vec<Reader> {
        self.levels.into_iter().rev().flatten().collect()
    }
}

/// The inputs' bytes one after another. A file that does not end with an end gets one, as GNU's lines do.
struct Feed<'a> { names: &'a [&'static [u8]], at: usize, cur: Option<In>, end: u8 }

impl Feed<'_> {
    /// Appends up to `max` bytes to `text`; false at the end of all of them.
    fn fill(&mut self, text: &mut Vec<u8>, max: usize) -> bool {
        loop {
            if self.cur.is_none() {
                let Some(&name) = self.names.get(self.at) else { return false };
                self.at += 1;
                let f = open_or_die(name);
                // A regular file's size is known: the text gets room for it at once, not a megabyte at a time, which would copy it as it grows.
                if f.regular { text.reserve(f.size.min(1 << 30) as usize) }
                self.cur = Some(f);
            }
            let Some(f) = self.cur.as_ref() else { return false };
            match f.read(text, max) {
                Ok(n) if n > 0 => return true,
                Ok(_) => {}
                Err(e) => die(2, [b"read failed: ", &quoted_if(self.names[self.at - 1])[..], b": ", error_text(e).as_bytes()].concat()),
            }
            self.cur = None;
            if text.last().is_some_and(|b| *b != self.end) { text.push(self.end); return true }
        }
    }
}

/// The memory budget for a text of `n` bytes, the one that counts when there is no -S. Small texts have none, so they never ask.
fn budget_for(limit: &mut Option<u64>, n: usize) -> u64 {
    match *limit {
        Some(l) => l,
        None if n as u64 <= 1 << 20 => u64::MAX,
        None => *limit.insert(memory_budget().max(MIN_BUDGET)),
    }
}

/// Reads all inputs into `text`, and returns it with the limit it was read under. With `spill` (the order and how many runs merge at
/// once), a text that is more than the memory budget (`auto`, the test budget, or else what the memory allows) is sorted into runs as
/// it is read, in whole lines, of `run` bytes (-S) if given, and then `text` has the rest; the runs are returned. So -S doesn't matter
/// for a text that fits. Nothing counts the lines while the text is read: that would be a pass over all of it.
fn gather<'a>(names: &[&'static [u8]], end: u8, run: Option<u64>, auto: Option<u64>, spill: Option<(&'a Order<'a>, usize)>) -> (Vec<u8>, u64, Vec<Reader>) {
    let mut feed = Feed { names, at: 0, cur: None, end };
    let mut text = Vec::new();
    let Some((o, fan)) = spill else {
        while feed.fill(&mut text, 1 << 20) {}
        return (text, u64::MAX, Vec::new());
    };
    let mut pile = Pile::new(o, fan, end);
    let mut limit = auto;
    // The end of the last complete line in `text`, 0 if none.
    let mut last = 0usize;
    loop {
        let before = text.len();
        if !feed.fill(&mut text, 1 << 20) { break }
        if let Some(p) = memchr::memrchr(end, &text[before..]) { last = before + p + 1 }
        let lim = budget_for(&mut limit, text.len());
        if lim != u64::MAX && text.len() as u64 > lim && last > 0 {
            pile.spill_text(&text[..last], run.unwrap_or(lim));
            text.drain(..last);
            last = 0;
        }
    }
    let lim = budget_for(&mut limit, text.len());
    if pile.levels.iter().all(Vec::is_empty) { return (text, lim, Vec::new()) }
    if !text.is_empty() { pile.spill_text(&text, run.unwrap_or(lim)) }
    text.clear();
    (text, lim, pile.finish())
}

/// What the file of an input is, by its name; `-` is standard input.
fn stat_input(name: &[u8]) -> Result<libc::stat, i32> {
    if name == b"-" { return stat_of(0) }
    let mut s = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::stat(cstr(name).as_ptr(), &mut s) } < 0 { return Err(errno()) }
    Ok(s)
}

/// The size of an input that is a regular file, when that is known before it is read.
fn known_size(name: &[u8]) -> Option<u64> {
    let st = stat_input(name).ok()?;
    (st.st_mode & libc::S_IFMT == libc::S_IFREG).then_some(st.st_size as u64)
}

/// Before anything is read: if the inputs are files of known size and they don't fit in memory, the temporary folder must have room
/// for twice their size (the runs of a merge are on the disk along with the runs that it reads: 10 GB of input took 15 GB), or sort
/// fails now, not after the runs have filled the disk.
fn check_room(names: &[&[u8]], budget: impl FnOnce() -> u64) {
    let Some(total) = names.iter().map(|n| known_size(n)).sum::<Option<u64>>() else { return };
    if total <= 1 << 20 || total <= budget() { return }
    let dir = dirs()[0].as_slice();
    let mut s = unsafe { std::mem::zeroed::<libc::statvfs>() };
    if unsafe { libc::statvfs(cstr(dir).as_ptr(), &mut s) } != 0 { return }
    let free = s.f_bavail as u64 * s.f_frsize as u64;
    if free < 2 * total {
        die(2, [b"sort: not enough room in ", &quoted(dir)[..], format!(" for the temporary files: {} bytes needed, {free} available", 2 * total).as_bytes()].concat())
    }
}

/// The dev and inode of a file by its name, or of standard input.
fn identity(name: &[u8]) -> Result<(u64, u64), i32> {
    let st = stat_input(name)?;
    Ok((st.st_dev as u64, st.st_ino as u64))
}

pub fn sort(args: &[&'static [u8]]) -> i32 {
    let f = opts::read(args, "-+bcCdfghik:mMno:rRsS:t:T:uVy:z", &[("ignore-leading-blanks", 0, 'b' as i32), ("check", 2, L), ("compress-program", 1, L + 1), ("debug", 0, L + 2), ("dictionary-order", 0, 'd' as i32),
        ("ignore-case", 0, 'f' as i32), ("files0-from", 1, L + 3), ("general-numeric-sort", 0, 'g' as i32), ("ignore-nonprinting", 0, 'i' as i32), ("key", 1, 'k' as i32), ("merge", 0, 'm' as i32), ("month-sort", 0, 'M' as i32),
        ("numeric-sort", 0, 'n' as i32), ("human-numeric-sort", 0, 'h' as i32), ("version-sort", 0, 'V' as i32), ("random-sort", 0, 'R' as i32), ("random-source", 1, L + 4), ("sort", 1, L + 5), ("output", 1, 'o' as i32),
        ("reverse", 0, 'r' as i32), ("stable", 0, 's' as i32), ("batch-size", 1, L + 6), ("buffer-size", 1, 'S' as i32), ("field-separator", 1, 't' as i32), ("temporary-directory", 1, 'T' as i32), ("unique", 0, 'u' as i32),
        ("zero-terminated", 0, 'z' as i32), ("parallel", 1, L + 7)], 2);
    let (mut all, mut keys, mut check, mut unique, mut stable, mut sep, mut end, mut to, mut from, mut salt) = (How::default(), Vec::new(), None, false, false, None, b'\n', None, None, now().1 as u64 ^ std::process::id() as u64);
    let (mut merge, mut names, mut old, mut debug) = (false, Vec::new(), None, false);
    let (mut temps, mut buffer, mut fan) = (Vec::new(), None, FAN_IN);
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
            107 => keys.push(key(v.unwrap())), 109 => merge = true, 121 => {}
            84 => temps.push(v.unwrap()),
            83 => buffer = Some(match buffer_size(v.unwrap()) { Ok(b) => b.max(MIN_BUDGET), Err(e) => die(2, e) }),
            o if o == L + 6 || o == L + 7 => {
                let (v, name, least) = (v.unwrap(), if o == L + 6 { "batch-size" } else { "parallel" }, if o == L + 6 { 2 } else { 1 });
                match parse(v) {
                    None => die(2, [format!("invalid --{name} argument ").as_bytes(), &quote(v)].concat()),
                    Some(n) if n >= least => if o == L + 6 { fan = n.min(1 << 20) as usize } else { PARALLEL.store(n.min(1 << 16) as usize, Relaxed) },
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
        // Comparing bytes is what the C.UTF-8 locale orders by, so there GNU's message names that locale; other locales are not implemented.
        match ["LC_ALL", "LC_COLLATE", "LANG"].iter().find_map(|n| var(n)).filter(|v| !v.is_empty()) {
            Some(v) if matches!(&v.to_ascii_lowercase()[..], b"c.utf-8" | b"c.utf8") => warn([&b"text ordering performed using "[..], &quote(v)[..], b" sorting rules"].concat()),
            _ => warn("text ordering performed using simple byte comparison"),
        }
        warnings(&keys, &all, sep, unique || stable, only);
    }
    let reverse = all.reverse;
    let o = Order { keys: &keys, sep, salt, reverse, unique, stable };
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
    // For the tests only: SORT_TEST_BUDGET, in bytes, is the memory budget as it is (without the minimum), and the size of the runs.
    let test = var("SORT_TEST_BUDGET").and_then(|v| std::str::from_utf8(v).ok()?.parse::<u64>().ok());
    if let Some(b) = test { buffer = Some(b) }
    if check.is_none() && !merge { check_room(&names, || test.unwrap_or_else(|| memory_budget().max(MIN_BUDGET))) }
    let _ = GIVEN.set(temps);
    let put = |out: &mut Out, l: &[u8]| {
        if !debug { out.put(l); return out.byte(end) }
        out.put(&l.iter().map(|b| if *b == b'\t' { b'>' } else { *b }).collect::<Vec<_>>());
        out.byte(b'\n');
        for k in &keys { underline(l, Some(k), sep, out) }
        if keys.is_empty() || !(unique || stable) { underline(l, None, sep, out) }
    };
    if merge && check.is_none() {
        // Each input is read as the merge needs it. One that is the output would be cut short first: it is copied before the output is cut.
        let mut inputs = Vec::new();
        for &name in &names {
            let collide = match (to, identity(name)) {
                (Some(fd), Ok(id)) => identity_of_fd(fd).is_ok_and(|x| x == id),
                _ => false,
            };
            if collide {
                let mut r = Reader::file(name, end);
                let mut sp = Spill::new(&dirs()[0]);
                let mut line = Vec::new();
                while r.next(&mut line) { sp.put(&line); sp.put(&[end]) }
                inputs.push(Reader::run(sp.done(), end));
            } else {
                inputs.push(Reader::file(name, end));
            }
        }
        let mut out = Out::new(2);
        if let Some(fd) = to { unsafe { libc::ftruncate(fd, 0) }; out = Out::to(fd, 2) }
        merge_all(inputs, fan, dirs(), &o, end, &mut |l| put(&mut out, l));
        out.flush();
        return 0;
    }
    let (text, lim, runs) = gather(&names, end, buffer, test, (check.is_none()).then_some((&o, fan)));
    if let Some(quiet) = check {
        let mut before: Option<&[u8]> = None;
        for (n, l) in Lines(&text, end).enumerate() {
            if before.is_some_and(|p| { let x = o.full(p, l); x == Greater || (unique && x == Equal) }) {
                if !quiet { warn([&quoted_if(names[0])[..], format!(":{}: disorder: ", n + 1).as_bytes(), l].concat()) }
                return 1;
            }
            before = Some(l);
        }
        return 0;
    }
    let mut out = Out::new(2);
    if let Some(fd) = to { unsafe { libc::ftruncate(fd, 0) }; out = Out::to(fd, 2) }
    if runs.is_empty() {
        // Sorted in memory if the index fits; if not, as runs, which are then merged, as for a text that was too big to read.
        if !text.is_empty() && !sorted(&text, end, &o, lim, &mut |l| put(&mut out, l)) {
            let mut pile = Pile::new(&o, fan, end);
            pile.spill_text(&text, buffer.unwrap_or(lim));
            merge_all(pile.finish(), fan, dirs(), &o, end, &mut |l| put(&mut out, l));
        }
    } else {
        merge_all(runs, fan, dirs(), &o, end, &mut |l| put(&mut out, l));
    }
    out.flush();
    0
}

/// The dev and inode of an open file.
fn identity_of_fd(fd: i32) -> Result<(u64, u64), i32> {
    let st = stat_of(fd)?;
    Ok((st.st_dev as u64, st.st_ino as u64))
}
