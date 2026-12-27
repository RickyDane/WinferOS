//! cat, head, wc, cut, nl and uniq.
use crate::opts::{self, L, bad, size};
use crate::re::{Opts, Re, Whole};
use crate::util::*;
use memchr::{memchr, memchr_iter, memrchr};

pub const CHUNK: usize = 1 << 17;

/// The lines of a text that ends with `.1`.
pub struct Lines<'a>(pub &'a [u8], pub u8);

impl<'a> Iterator for Lines<'a> {
    type Item = &'a [u8];
    #[inline]
    fn next(&mut self) -> Option<&'a [u8]> {
        let n = memchr(self.1, self.0)?;
        let l = &self.0[..n];
        self.0 = &self.0[n + 1..];
        Some(l)
    }
}

/// Calls `one` for every line of a file, without its end.
fn each_line(f: &In, end: u8, mut one: impl FnMut(&[u8])) -> Result<(), i32> {
    let mut buf = Vec::new();
    loop {
        let old = buf.len();
        if f.read(&mut buf, CHUNK)? == 0 { break }
        let Some(last) = memrchr(end, &buf[old..]).map(|p| old + p) else { continue };
        for l in Lines(&buf[..last + 1], end) { one(l) }
        buf.drain(..last + 1);
    }
    if !buf.is_empty() { one(&buf) }
    Ok(())
}

fn or_stdin(names: Vec<&'static [u8]>) -> Vec<&'static [u8]> {
    if names.is_empty() { vec![b"-"] } else { names }
}

fn failure(name: &[u8], e: i32) -> Vec<u8> {
    [&quoted_if(name)[..], b": ", error_text(e).as_bytes()].concat()
}

pub fn cat(args: &[&'static [u8]]) -> i32 {
    let f = opts::read(args, "benstuvAET", &[("number-nonblank", 0, 'b' as i32), ("number", 0, 'n' as i32), ("squeeze-blank", 0, 's' as i32), ("show-nonprinting", 0, 'v' as i32),
        ("show-ends", 0, 'E' as i32), ("show-tabs", 0, 'T' as i32), ("show-all", 0, 'A' as i32)], 1);
    let (mut number_all, mut number_some, mut ends, mut squeeze, mut tabs, mut odd) = (false, false, false, false, false, false);
    for (o, _) in f.opts {
        match o as u8 {
            b'b' => number_some = true, b'e' => { ends = true; odd = true } b'n' => number_all = true, b's' => squeeze = true,
            b't' => { tabs = true; odd = true } b'v' => odd = true, b'A' => { ends = true; tabs = true; odd = true } b'E' => ends = true, b'T' => tabs = true, _ => {}
        }
    }
    let (mut code, mut out, mut buf) = (0, Out::new(1), Vec::new());
    let output = output_file();
    let (mut n, mut start, mut blank, mut cr) = (0u64, true, 0, false);
    let plain = !(number_all || number_some || ends || squeeze || tabs || odd);
    let simple = number_all && !(number_some || ends || squeeze || tabs || odd);
    for name in or_stdin(f.rest) {
        let f = match input(name) { Ok(f) => f, Err(e) => { out.warn(failure(name, e)); code = 1; continue } };
        if output == Some(f.ino) {
            let at = f.seek(0, libc::SEEK_CUR);
            let append = unsafe { libc::fcntl(1, libc::F_GETFL) } & libc::O_APPEND != 0;
            if at >= 0 && at < unsafe { libc::lseek(1, 0, if append { libc::SEEK_END } else { libc::SEEK_CUR }) } as i64 {
                out.warn([&quoted_if(name)[..], b": input file is output file"].concat());
                code = 1;
                continue;
            }
        }
        loop {
            buf.clear();
            match f.read(&mut buf, CHUNK) { Ok(0) => break, Ok(_) => {} Err(e) => { out.warn(failure(name, e)); code = 1; break } }
            if plain { out.direct(&buf); continue }
            if simple {
                for line in buf.split_inclusive(|b| *b == b'\n') {
                    if start { n += 1; if out.buf.len() > 60000 { out.flush() } number(&mut out.buf, n, 6); out.buf.push(b'\t') }
                    out.put(line);
                    start = line.ends_with(b"\n");
                }
            } else {
                for &c in &buf {
                    if out.buf.len() > 60000 { out.flush() }
                    let o = &mut out.buf;
                    if std::mem::take(&mut cr) { o.extend_from_slice(if c == b'\n' { b"^M" } else { b"\r" }) }
                    if c == b'\n' {
                        if start {
                            blank += 1;
                            if squeeze && blank > 1 { continue }
                            if number_all && !number_some { n += 1; number(o, n, 6); o.push(b'\t') }
                        }
                        if ends { o.push(b'$') }
                        o.push(b'\n');
                        start = true;
                        continue;
                    }
                    if start {
                        blank = 0;
                        start = false;
                        if number_all || number_some { n += 1; number(o, n, 6); o.push(b'\t') }
                    }
                    match c {
                        b'\t' if tabs => o.extend_from_slice(b"^I"),
                        b'\t' => o.push(c),
                        b'\r' if ends && !odd => cr = true,
                        _ if odd => {
                            let low = if c >= 0x80 { o.extend_from_slice(b"M-"); c - 0x80 } else { c };
                            if low < 0x20 { o.extend_from_slice(&[b'^', low + 64]) } else if low == 0x7f { o.extend_from_slice(b"^?") } else { o.push(low) }
                        }
                        _ => o.push(c),
                    }
                }
            }
            if !f.regular { out.flush() }
        }
    }
    if cr { out.byte(b'\r') }
    out.flush();
    code
}

pub fn heading(out: &mut Out, name: &[u8], first: &mut bool) {
    if !std::mem::replace(first, false) { out.byte(b'\n') }
    out.put(b"==> ");
    out.put(if name == b"-" { b"standard input" } else { name });
    out.put(b" <==\n");
}

pub fn count(v: &[u8], lines: bool) -> u64 {
    size(v).unwrap_or_else(|| die(1, [&b"invalid number of "[..], if lines { b"lines" } else { b"bytes" }, b": ", &quote(v)].concat()))
}

pub fn head(args: &[&'static [u8]]) -> i32 {
    let (mut lines, mut n, mut but, mut show, mut end) = (true, 10, false, None, b'\n');
    let mut args = args;
    // -5, -5c, -5kq
    if let Some(a) = args.first().filter(|a| a.len() > 1 && a[0] == b'-' && a[1].is_ascii_digit()) {
        let d = a.iter().skip(1).take_while(|b| b.is_ascii_digit()).count() + 1;
        n = parse(&a[1..d]).unwrap();
        for c in &a[d..] {
            match c {
                b'c' => lines = false, b'l' => lines = true, b'q' => show = Some(false), b'v' => show = Some(true), b'z' => end = 0,
                b'b' => { lines = false; n *= 512 } b'k' => { lines = false; n *= 1024 } b'm' => { lines = false; n *= 1 << 20 }
                c => bad(1, format!("invalid trailing option -- {}", *c as char)),
            }
        }
        args = &args[1..];
    }
    let f = opts::read(args, "c:n:qvz0123456789", &[("bytes", 1, 'c' as i32), ("lines", 1, 'n' as i32), ("quiet", 0, 'q' as i32), ("silent", 0, 'q' as i32), ("verbose", 0, 'v' as i32), ("zero-terminated", 0, 'z' as i32)], 1);
    for (o, v) in f.opts {
        match o as u8 {
            c @ (b'c' | b'n') => {
                lines = c == b'n';
                let v = v.unwrap();
                but = v.first() == Some(&b'-');
                n = count(if but { &v[1..] } else { v }, lines);
            }
            b'q' => show = Some(false), b'v' => show = Some(true), b'z' => end = 0,
            c => bad(1, format!("invalid trailing option -- {}", c as char)),
        }
    }
    let names = or_stdin(f.rest);
    let (mut out, mut code, mut first, mut buf) = (Out::new(1), 0, true, Vec::new());
    for name in &names {
        let f = match input(name) {
            Ok(f) => f,
            Err(e) => { out.warn([b"cannot open ", &quoted(name)[..], b" for reading: ", error_text(e).as_bytes()].concat()); code = 1; continue }
        };
        if show.unwrap_or(names.len() > 1) { heading(&mut out, name, &mut first) }
        let r = if but { all_but(&f, n, lines, end, &mut out) } else { (|| {
            let mut left = n;
            while left > 0 {
                buf.clear();
                // Small steps at first: mostly a few lines are wanted.
                if f.read(&mut buf, if !lines { left.min(CHUNK as u64) as usize } else if left > 1000 { CHUNK } else { 1 << 14 })? == 0 { break }
                let mut take = buf.len();
                if !lines {
                    left -= take as u64;
                } else {
                    for p in memchr_iter(end, &buf) {
                        left -= 1;
                        if left == 0 { take = p + 1; break }
                    }
                }
                out.put(&buf[..take]);
                // What follows in the shell's file goes on where this ended.
                if take < buf.len() && f.fd == 0 && f.regular { f.seek(take as i64 - buf.len() as i64, libc::SEEK_CUR); }
            }
            Ok(())
        })() };
        if let Err(e) = r { out.warn([b"error reading ", &quoted(if *name == b"-" { b"standard input" } else { name })[..], b": ", error_text(e).as_bytes()].concat()); code = 1 }
    }
    out.flush();
    code
}

/// Everything except the last `n`.
fn all_but(f: &In, n: u64, lines: bool, end: u8, out: &mut Out) -> Result<(), i32> {
    let mut buf = Vec::new();
    // Ends of the lines that may still be among the last ones.
    let mut ends = std::collections::VecDeque::new();
    let mut gone = 0u64;
    let start = if f.fd == 0 && f.regular { f.seek(0, libc::SEEK_CUR) } else { -1 };
    loop {
        let old = buf.len();
        let got = f.read(&mut buf, CHUNK)?;
        let upto = if !lines {
            (buf.len() as u64).saturating_sub(n) as usize
        } else {
            ends.extend(memchr_iter(end, &buf[old..]).map(|p| gone + (old + p) as u64 + 1));
            // A last line without an end counts, too.
            if got == 0 && !buf.is_empty() && *buf.last().unwrap() != end { ends.push_back(gone + buf.len() as u64) }
            let mut upto = 0;
            while ends.len() as u64 > n { upto = (ends.pop_front().unwrap() - gone) as usize }
            upto
        };
        out.put(&buf[..upto]);
        buf.drain(..upto);
        gone += upto as u64;
        if got == 0 {
            // The next command goes on behind what was printed.
            if start >= 0 { f.seek(start + gone as i64, libc::SEEK_SET); }
            return Ok(());
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Counts { lines: u64, words: u64, chars: u64, bytes: u64, longest: u64 }

/// White space between words: glibc's, and spaces that don't break.
fn is_space(c: char) -> bool {
    match c {
        '\t'..='\r' | ' ' => true,
        c if c.is_ascii() => false,
        c => matches!(c as u32, 0xa0 | 0x2007 | 0x202f | 0x2060) || crate::tables::SPACE.iter().any(|r| (r.0..=r.1).contains(&(c as u32))),
    }
}

pub fn wc(args: &[&'static [u8]]) -> i32 {
    let f = opts::read(args, "clLmw", &[("bytes", 0, 'c' as i32), ("chars", 0, 'm' as i32), ("lines", 0, 'l' as i32), ("words", 0, 'w' as i32), ("debug", 0, L), ("files0-from", 1, L + 1), ("max-line-length", 0, 'L' as i32), ("total", 1, L + 2)], 1);
    let (mut l, mut w, mut m, mut c, mut long, mut from, mut total) = (false, false, false, false, false, None, 0);
    for (o, v) in f.opts {
        match o {
            108 => l = true, 119 => w = true, 109 => m = true, 99 => c = true, 76 => long = true,
            o if o == L + 1 => from = v,
            o if o == L + 2 => total = opts::word("--total", v.unwrap(), &[("auto", 0), ("always", 1), ("only", 2), ("never", 3)], 1),
            _ => {}
        }
    }
    if !(l || w || m || c || long) { l = true; w = true; c = true }
    if from.is_some() && !f.rest.is_empty() { bad(1, [b"extra operand ", &quoted(f.rest[0])[..], b"\nfile operands cannot be combined with --files0-from"].concat()) }
    let names = from.map_or(f.rest, |v| names_from(v, 1));
    let named = !names.is_empty() || from.is_some();
    let names = if from.is_some() { names } else { or_stdin(names) };
    let columns = [l, w, m, c, long].iter().filter(|x| **x).count();
    let wide = {
        // As wide as the sizes of all files together need; what has no size may be anything.
        let st: Vec<_> = names.iter().map(|n| if *n == b"-" { stat_of(0) } else { stat(n) }).collect();
        // (Names from a pipe aren't looked at before they are counted.)
        let piped = from.is_some_and(|v| input(v).is_ok_and(|f| !f.regular));
        if total == 2 || piped || (names.len() == 1 && columns == 1) { 1 } else {
            let sum = st.iter().flatten().filter(|s| is(s, libc::S_IFREG)).fold(0u64, |a, s| a.saturating_add(s.st_size as u64));
            digits(sum).max(if st.iter().flatten().all(|s| is(s, libc::S_IFREG)) { 1 } else { 7 })
        }
    };
    let (mut out, mut code, mut sum) = (Out::new(1), 0, Counts::default());
    let mut over = [false; 4];
    let print = |out: &mut Out, n: &Counts, name: Option<&[u8]>| {
        let mut first = true;
        for (on, v) in [(l, n.lines), (w, n.words), (m, n.chars), (c, n.bytes), (long, n.longest)] {
            if !on { continue }
            if !std::mem::replace(&mut first, false) { out.buf.push(b' ') }
            number(&mut out.buf, v, wide);
        }
        if let Some(name) = name {
            out.byte(b' ');
            out.put(&if name.contains(&b'\n') { shell_quote(name, false) } else { name.to_vec() });
        }
        out.byte(b'\n');
    };
    for name in &names {
        let f = match input(name) { Ok(f) => f, Err(e) => { out.warn(failure(name, e)); code = 1; continue } };
        let mut n = Counts::default();
        match counted(&f, l, w || m || long, long, &mut n) { Ok(()) => {} Err(e) => { out.warn(failure(name, e)); code = 1 } }
        for (i, (all, n)) in [(&mut sum.lines, n.lines), (&mut sum.words, n.words), (&mut sum.chars, n.chars), (&mut sum.bytes, n.bytes)].into_iter().enumerate() {
            over[i] |= all.checked_add(n).is_none();
            *all = all.saturating_add(n);
        }
        sum.longest = sum.longest.max(n.longest);
        if total != 2 { print(&mut out, &n, if named { Some(name) } else { None }) }
    }
    if total == 1 || total == 2 || (total == 0 && names.len() > 1) {
        for (over, all, what) in [(over[0], &mut sum.lines, "lines"), (over[1], &mut sum.words, "words"), (over[2], &mut sum.chars, "characters"), (over[3], &mut sum.bytes, "bytes")] {
            if over { *all = u64::MAX; out.warn(format!("total {what}: {}", error_text(libc::EOVERFLOW))); code = 1 }
        }
        print(&mut out, &sum, if total == 2 { None } else { Some(b"total") });
    }
    out.flush();
    code
}

fn stat(name: &[u8]) -> Result<libc::stat, i32> {
    let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::stat(cstr(name).as_ptr(), &mut st) } < 0 { Err(errno()) } else { Ok(st) }
}

fn counted(f: &In, lines: bool, text: bool, long: bool, n: &mut Counts) -> Result<(), i32> {
    if !lines && !text && f.regular {
        // Files in /proc and /sys have no size or a whole page: the end is always read.
        let to = if f.size % 4096 != 0 { f.size } else { f.size - f.size % (CHUNK as u64 + 1) } as i64;
        let at = f.seek(0, libc::SEEK_CUR);
        if at >= 0 && at < to && f.seek(to, libc::SEEK_SET) == to {
            n.bytes = (to - at) as u64;
            if f.size % 4096 != 0 { return Ok(()) }
        }
    }
    let (mut buf, mut inside, mut width) = (Vec::new(), false, 0u64);
    if long { unsafe { libc::setlocale(libc::LC_CTYPE, c"C.UTF-8".as_ptr()) }; }
    let utf8 = utf8_locale();
    loop {
        // The rest of a character that the last piece cut.
        let old = buf.len();
        let got = f.read(&mut buf, CHUNK)?;
        if got == 0 && old == 0 { break }
        n.bytes += got as u64;
        if lines { n.lines += memchr_iter(b'\n', &buf[old..]).count() as u64 }
        if !text { buf.clear(); if got == 0 { break } continue }
        let mut i = 0;
        while i < buf.len() {
            let b = buf[i];
            let len = if b < 0x80 { 1 } else {
                let len = char_len(&buf, i);
                if len == 1 && utf8 && got > 0 && buf.len() - i < 4 && std::str::from_utf8(&buf[i..]).is_err_and(|e| e.error_len().is_none()) { break }
                len
            };
            let c = if b < 0x80 { Some(b as char) } else if len > 1 { std::str::from_utf8(&buf[i..i + len]).unwrap().chars().next() } else { None };
            i += len;
            if c.is_some() || !utf8 { n.chars += 1 }
            match c {
                Some('\n' | '\r' | '\u{c}') => { n.longest = n.longest.max(width); width = 0 }
                Some('\t') => width += 8 - width % 8,
                Some(c) if long => width += if c.is_ascii() { (' '..='~').contains(&c) as u64 } else { unsafe extern "C" { fn wcwidth(c: i32) -> i32; } (unsafe { wcwidth(c as i32) }).max(0) as u64 },
                _ => {}
            }
            let space = c.is_some_and(is_space);
            if !space && !inside { n.words += 1 }
            inside = !space;
        }
        buf.drain(..i);
        if got == 0 { break }
    }
    n.longest = n.longest.max(width);
    Ok(())
}

/// `1-200`, `3,5-`, `-7` as ranges from 0, ends excluded; those that overlap are one.
fn list(v: &[u8], fields: bool) -> Vec<(usize, usize)> {
    let zero = || -> ! { bad(1, if fields { "fields are numbered from 1" } else { "byte/character positions are numbered from 1" }) };
    let mut r = Vec::new();
    // The number being read, and what came in front of the dash.
    let (mut n, mut from, mut i): (Option<u64>, Option<u64>, usize) = (None, None, 0);
    loop {
        match v.get(i) {
            Some(b'-') => {
                if from.is_some() { bad(1, if fields { "invalid field range" } else { "invalid byte or character range" }) }
                if n == Some(0) { zero() }
                // Without a start: 0.
                from = Some(n.take().unwrap_or(0));
            }
            None | Some(b',' | b' ' | b'\t') => {
                r.push(match (from.take(), n.take()) {
                    (Some(0), None) => bad(1, "invalid range with no endpoint: -"),
                    (Some(a), None) => (a as usize - 1, usize::MAX),
                    (Some(a), Some(b)) => { if b < a.max(1) { bad(1, "invalid decreasing range") } (a.max(1) as usize - 1, b as usize) }
                    (None, None | Some(0)) => zero(),
                    (None, Some(n)) => (n as usize - 1, n as usize),
                });
                if i == v.len() { break }
            }
            Some(b'0'..=b'9') => {
                let end = i + v[i..].iter().take_while(|c| c.is_ascii_digit()).count();
                let x = parse(&v[i..end]).unwrap();
                if x == u64::MAX { bad(1, [if fields { &b"field number "[..] } else { b"byte/character offset " }, &quote(&v[i..end]), b" is too large"].concat()) }
                n = Some(x);
                i = end;
                continue;
            }
            _ => bad(1, [if fields { &b"invalid field value "[..] } else { b"invalid byte/character position " }, &quote(&v[i..])].concat()),
        }
        i += 1;
    }
    r.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (a, b) in r {
        match merged.last_mut() { Some(l) if a < l.1 => l.1 = l.1.max(b), _ => merged.push((a, b)) }
    }
    merged
}

pub fn cut(args: &[&'static [u8]]) -> i32 {
    let f = opts::read(args, "b:c:d:f:nsz", &[("bytes", 1, 'b' as i32), ("characters", 1, 'c' as i32), ("fields", 1, 'f' as i32), ("delimiter", 1, 'd' as i32),
        ("only-delimited", 0, 's' as i32), ("output-delimiter", 1, L), ("complement", 0, L + 1), ("zero-terminated", 0, 'z' as i32)], 1);
    let (mut what, mut fields, mut by, mut only, mut between, mut rest, mut end) = (None, false, None, false, None, false, b'\n');
    for (o, v) in f.opts {
        match o {
            98 | 99 | 102 => {
                if what.is_some() { bad(1, "only one list may be specified") }
                fields = o == 102;
                what = v;
            }
            100 => { let v = v.unwrap(); if v.len() > 1 { bad(1, "the delimiter must be a single character") } by = Some(v.first().copied().unwrap_or(0)) }
            115 => only = true, 122 => end = 0,
            o if o == L => between = v,
            o if o == L + 1 => rest = true,
            _ => {}
        }
    }
    let Some(what) = what else { bad(1, "you must specify a list of bytes, characters, or fields") };
    if !fields && by.is_some() { bad(1, "an input delimiter may be specified only when operating on fields") }
    if !fields && only { bad(1, "suppressing non-delimited lines makes sense\n\tonly when operating on fields") }
    let mut ranges = list(what, fields);
    if rest {
        let mut at = 0;
        let mut other = Vec::new();
        for &(a, b) in &ranges { if a > at { other.push((at, a)) } at = at.max(b) }
        if at < usize::MAX { other.push((at, usize::MAX)) }
        ranges = other;
    }
    let by = by.unwrap_or(b'\t');
    let glue: &[u8] = match between { Some(b"") => b"\0", Some(g) => g, None => std::slice::from_ref(&by) };
    let (mut out, mut code, mut ends) = (Out::new(1), 0, Vec::new());
    let most = ranges.last().map_or(0, |r| r.1);
    let mut one = |out: &mut Out, l: &[u8]| {
        if !fields {
            let mut some = false;
            for &(a, b) in &ranges {
                if a >= l.len() { break }
                if some && between.is_some() { out.put(glue) }
                some = true;
                out.put(&l[a..b.min(l.len())]);
            }
        } else {
            ends.clear();
            // No further than the last field asked for; the end after that one doesn't matter.
            ends.extend(l.iter().enumerate().filter(|(_, b)| **b == by).map(|(i, _)| i).take(most.max(1)));
            if ends.is_empty() {
                if only { return }
                out.put(l);
            } else {
                if ends.len() < most.max(1) { ends.push(l.len()) }
                let mut some = false;
                for &(a, b) in &ranges {
                    if a >= ends.len() { break }
                    let b = b.min(ends.len());
                    if some { out.put(glue) }
                    some = true;
                    if between.is_none() { out.put(&l[if a == 0 { 0 } else { ends[a - 1] + 1 }..ends[b - 1]]) } else {
                        for k in a..b { if k > a { out.put(glue) } out.put(&l[if k == 0 { 0 } else { ends[k - 1] + 1 }..ends[k]]) }
                    }
                }
            }
        }
        out.byte(end);
    };
    for name in or_stdin(f.rest) {
        let r = input(name).and_then(|f| {
            // Lines as fields: the whole text is one record.
            if fields && by == end {
                let mut b = Vec::new();
                f.read_all(&mut b)?;
                if !b.is_empty() { one(&mut out, b.strip_suffix(&[end]).unwrap_or(&b)) }
                return Ok(());
            }
            each_line(&f, end, |l| one(&mut out, l))
        });
        if let Err(e) = r { out.warn(failure(name, e)); code = 1 }
    }
    out.flush();
    code
}

enum Style { All, Some, None, Re(Box<Re>) }

pub fn nl(args: &[&'static [u8]]) -> i32 {
    let f = opts::read(args, "h:b:f:v:i:pl:s:w:n:d:", &[("header-numbering", 1, 'h' as i32), ("body-numbering", 1, 'b' as i32), ("footer-numbering", 1, 'f' as i32), ("starting-line-number", 1, 'v' as i32),
        ("line-increment", 1, 'i' as i32), ("no-renumber", 0, 'p' as i32), ("join-blank-lines", 1, 'l' as i32), ("number-separator", 1, 's' as i32), ("number-width", 1, 'w' as i32), ("number-format", 1, 'n' as i32), ("section-delimiter", 1, 'd' as i32)], 1);
    let mut styles = [Style::None, Style::Some, Style::None];
    let (mut from, mut step, mut keep, mut join, mut sep, mut width, mut format, mut mark) = (1i64, 1i64, false, 1i64, &b"\t"[..], 6i64, b'r', b"\\:".to_vec());
    let mut wrong = false;
    let int = |v: &[u8], what: &str, least: i64| {
        let why = match parse_signed(v) {
            Some(_) => match std::str::from_utf8(v).ok().and_then(|s| s.parse::<i128>().ok()).and_then(|n| i64::try_from(n).ok()) {
                None => ": Value too large for defined data type",
                Some(n) if n >= least => return n,
                Some(_) => ": Numerical result out of range",
            },
            None => "",
        };
        die(1, [format!("invalid {what}: ").as_bytes(), &quote(v), why.as_bytes()].concat())
    };
    for (o, v) in f.opts {
        let v = v.unwrap_or(b"");
        match o as u8 {
            c @ (b'h' | b'b' | b'f') => {
                let (k, what) = match c { b'h' => (0, "header"), b'b' => (1, "body"), _ => (2, "footer") };
                styles[k] = match v {
                    b"a" => Style::All, b"t" => Style::Some, b"n" => Style::None,
                    [b'p', p @ ..] => Style::Re(Box::new(Re::new(&[p], false, Whole::No, false, Opts { utf8: utf8_locale(), sed: true, ..Opts::default() }).unwrap_or_else(|e| die(1, e)))),
                    _ => { warn([format!("invalid {what} numbering style: ").as_bytes(), &quote(v)].concat()); wrong = true; Style::None }
                }
            }
            b'v' => from = int(v, "starting line number", i64::MIN),
            b'i' => step = int(v, "line number increment", i64::MIN),
            b'p' => keep = true,
            b'l' => join = int(v, "line number of blank lines", 0),
            b's' => sep = v,
            b'w' => width = int(v, "line number field width", 1),
            b'n' => format = match v { b"ln" => b'l', b"rn" => b'r', b"rz" => b'z', _ => { warn([b"invalid line numbering format: ", &quote(v)[..]].concat()); wrong = true; b'r' } },
            _ => mark = if v.len() == 1 { vec![v[0], b':'] } else { v.to_vec() },
        }
    }
    if wrong { opts::usage(1) }
    let marks = [mark.repeat(3), mark.repeat(2), mark.clone()];
    let (mut out, mut code, mut n, mut part, mut blanks) = (Out::new(1), 0, from, 1, 0);
    let mut over = false;
    let none = vec![b' '; width as usize + sep.len()];
    let mut one = |out: &mut Out, l: &[u8]| {
        if !mark.is_empty() && let Some(k) = marks.iter().position(|m| m == l) {
            part = k;
            if !keep { n = from; over = false }
            return out.byte(b'\n');
        }
        let wanted = match &mut styles[part] {
            Style::All => if join > 1 && l.is_empty() { blanks += 1; if blanks == join { blanks = 0; true } else { false } } else { blanks = 0; true },
            Style::Some => !l.is_empty(),
            Style::None => false,
            Style::Re(re) => { re.new_text(); re.find(l, 0, l.len()).is_some() }
        };
        if wanted {
            if over { out.warn("line number overflow"); exit(1) }
            if out.buf.len() > 60000 { out.flush() }
            if n >= 0 && format == b'r' { number(&mut out.buf, n as u64, width as usize) } else {
                let w = width as usize;
                let t = match format { b'l' => format!("{n:<w$}"), b'r' => format!("{n:>w$}"), _ => format!("{n:0>w$}", n = if n < 0 { format!("-{:0>1$}", -n, w.saturating_sub(1)) } else { n.to_string() }) };
                out.put(t.as_bytes());
            }
            out.put(sep);
            match n.checked_add(step) { Some(m) => n = m, None => over = true }
        } else {
            out.put(&none);
        }
        out.put(l);
        out.byte(b'\n');
    };
    for name in or_stdin(f.rest) {
        if let Err(e) = input(name).and_then(|f| each_line(&f, b'\n', |l| one(&mut out, l))) { out.warn(failure(name, e)); code = 1 }
    }
    out.flush();
    code
}

pub fn uniq(args: &[&'static [u8]]) -> i32 {
    let mut fields = 0u64;
    let f = opts::read(args, "-0123456789cdDf:is:uzw:", &[("count", 0, 'c' as i32), ("repeated", 0, 'd' as i32), ("all-repeated", 2, 'D' as i32), ("group", 2, L), ("ignore-case", 0, 'i' as i32),
        ("unique", 0, 'u' as i32), ("skip-fields", 1, 'f' as i32), ("skip-chars", 1, 's' as i32), ("check-chars", 1, 'w' as i32), ("zero-terminated", 0, 'z' as i32)], 1);
    let (mut count, mut twice, mut once, mut all, mut group, mut icase, mut skip, mut most, mut end) = (false, false, false, None, None, false, 0, u64::MAX, b'\n');
    let num = |v: Option<&[u8]>, what: &str| size(v.unwrap()).filter(|_| v.unwrap().last().unwrap().is_ascii_digit()).unwrap_or_else(|| die(1, [quoted_if(v.unwrap()), format!(": invalid number of {what}").into_bytes()].concat()));
    // `-5`: fields to skip, `+5`: characters.
    let (mut other, mut old, mut names) = (false, false, Vec::new());
    for (o, v) in f.opts {
        match o {
            1 => {
                let a = v.unwrap();
                match a.strip_prefix(b"+").and_then(parse) {
                    Some(n) => skip = n,
                    None if names.len() == 2 => bad(1, [b"extra operand ", &quote(a)[..]].concat()),
                    None => names.push(a),
                }
            }
            48..=57 => { if !std::mem::replace(&mut old, true) { fields = 0 } fields = fields.saturating_mul(10).saturating_add(o as u64 - 48) }
            99 => { count = true; other = true } 100 => { twice = true; other = true } 117 => { once = true; other = true }
            68 => { all = Some(v.map_or(0, |v| opts::word("--all-repeated", v, &[("none", 0), ("prepend", 1), ("separate", 2)], 1))); other = true }
            105 => icase = true, 122 => end = 0,
            102 => { old = false; fields = num(v, "fields to skip") } 115 => skip = num(v, "bytes to skip"), 119 => most = num(v, "bytes to compare"),
            _ => group = Some(v.map_or(2, |v| opts::word("--group", v, &[("prepend", 1), ("append", 3), ("separate", 2), ("both", 4)], 1))),
        }
    }
    names.extend(f.rest);
    if names.len() > 2 { bad(1, [b"extra operand ", &quote(names[2])[..]].concat()) }
    if group.is_some() && other { bad(1, "--group is mutually exclusive with -c/-d/-D/-u") }
    if count && all.is_some() { bad(1, "printing all duplicated lines and repeat counts is meaningless") }
    let name = names.first().copied().unwrap_or(b"-");
    let file = input(name).unwrap_or_else(|e| die(1, failure(name, e)));
    let mut out = Out::new(1);
    if let Some(o) = names.get(1).filter(|o| **o != b"-") { out = Out::to(create(o).unwrap_or_else(|e| die(1, failure(o, e))), 1) }
    let key = |l: &[u8]| -> (usize, usize) {
        let mut i = 0;
        let blank = |i: usize| match char_len(l, i) {
            1 => matches!(l[i], b' ' | b'\t' | b'\n'),
            n => { let c = std::str::from_utf8(&l[i..i + n]).unwrap().chars().next().unwrap() as u32; crate::tables::BLANK.iter().any(|r| (r.0..=r.1).contains(&c)) }
        };
        for _ in 0..fields {
            if i >= l.len() { break }
            while i < l.len() && blank(i) { i += char_len(l, i) }
            while i < l.len() && !blank(i) { i += char_len(l, i) }
        }
        // Characters, not bytes.
        let past = |i: usize, n: u64| {
            if n >= (l.len() - i) as u64 { return l.len() }
            let mut i = i;
            for _ in 0..n { if i >= l.len() { break } i += char_len(l, i) }
            i
        };
        let i = past(i, skip);
        (i, past(i, most))
    };
    let simple = fields == 0 && skip == 0 && most == u64::MAX && !icase;
    let (mut last, mut n, mut groups): (Vec<u8>, u64, u64) = (Vec::new(), 0, 0);
    let print = |out: &mut Out, l: &[u8], n: u64| {
        if group.is_some() || ((twice || all.is_some()) && n < 2) || (once && n > 1) { return }
        if count { if out.buf.len() > 60000 { out.flush() } number(&mut out.buf, n, 7); out.buf.push(b' ') }
        out.put(l);
        out.byte(end);
    };
    let r = each_line(&file, end, |l| {
        let same = n > 0 && if simple { l == last } else {
            let (a, b) = (key(l), key(&last));
            let (a, b) = (&l[a.0..a.1], &last[b.0..b.1]);
            if icase { a.eq_ignore_ascii_case(b) } else { a == b }
        };
        if let Some(g) = group {
            if !same && (n > 0 && matches!(g, 2 | 3 | 4) || n == 0 && matches!(g, 1 | 4) || n > 0 && g == 1) { out.byte(end) }
            out.put(l);
            out.byte(end);
        }
        if same {
            n += 1;
            if let Some(d) = all {
                if n == 2 {
                    if d == 1 || (d == 2 && groups > 0) { out.byte(end) }
                    groups += 1;
                }
                // The last one of them comes when the next line isn't the same.
                out.put(&last);
                out.byte(end);
                last.clear();
                last.extend_from_slice(l);
            }
            return;
        }
        if n > 0 { print(&mut out, &last, n) }
        last.clear();
        last.extend_from_slice(l);
        n = 1;
    });
    if let Err(e) = r { out.warn([b"error reading ", &quoted(name)[..], b": ", error_text(e).as_bytes()].concat()); return 1 }
    if n > 0 { print(&mut out, &last, n) }
    if n > 0 && matches!(group, Some(3 | 4)) { out.byte(end) }
    out.flush();
    0
}
