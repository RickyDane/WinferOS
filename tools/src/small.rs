//! cat, head, tail, wc, cut, nl and uniq.
use crate::util::*;
use memchr::{memchr, memchr_iter, memrchr, memrchr_iter};

const CHUNK: usize = 1 << 17;

/// Splits off the files; `f` gets each option and says how many of the words behind it belong to it.
fn words(args: &[&'static [u8]], mut f: impl FnMut(&'static [u8], Option<&'static [u8]>) -> Result<usize, Gnu>) -> Result<Vec<&'static [u8]>, Gnu> {
    let (mut files, mut i) = (Vec::new(), 0);
    while i < args.len() {
        let a = args[i];
        i += 1;
        if a == b"--" { files.extend(&args[i..]); break }
        if a.len() < 2 || a[0] != b'-' { files.push(a) } else { i += f(a, args.get(i).copied())? }
    }
    Ok(files)
}

/// The value of an option like `-n5`, `-n 5`.
fn value(a: &'static [u8], next: Option<&'static [u8]>) -> Result<(&'static [u8], usize), Gnu> {
    if a.len() > 2 { Ok((&a[2..], 0)) } else { next.map(|n| (n, 1)).ok_or(Gnu) }
}

fn same_as_output(files: &[In]) -> bool {
    stat_of(1).is_ok_and(|o| is(&o, libc::S_IFREG) && files.iter().any(|f| f.ino == (o.st_dev as u64, o.st_ino as u64)))
}

pub fn cat(args: &[&'static [u8]]) -> Res {
    let mut numbered = false;
    let names = words(args, |a, _| if a == b"-n" { numbered = true; Ok(0) } else { Err(Gnu) })?;
    let files = open_all(&names)?;
    if same_as_output(&files) { return Err(Gnu) }
    let mut out = Out::new("cat", 1);
    let mut buf = Vec::new();
    if !numbered {
        for f in &files {
            loop {
                buf.clear();
                if f.read(&mut buf, CHUNK) == 0 { break }
                out.direct(&buf);
            }
        }
        return Ok(0);
    }
    let (mut n, mut start) = (0u64, true);
    for f in &files {
        loop {
            buf.clear();
            if f.read(&mut buf, CHUNK) == 0 { break }
            for line in buf.split_inclusive(|b| *b == b'\n') {
                if start { n += 1; number(&mut out.buf, n, 6); out.buf.push(b'\t') }
                out.put(line);
                start = line.ends_with(b"\n");
            }
            if !f.regular { out.flush() }
        }
    }
    out.flush();
    Ok(0)
}

fn heading(out: &mut Out, f: &In, first: bool) {
    if !first { out.byte(b'\n') }
    out.put(b"==> ");
    out.put(if f.name == b"-" { b"standard input" } else { f.name });
    out.put(b" <==\n");
}

#[derive(Clone, Copy, PartialEq)]
enum Unit { Lines, Bytes }

/// `-5`, `-n 5`, `-c 5`, `-q`, `-v` of head and tail; also gives whether the count had a plus.
fn counts(args: &[&'static [u8]], tail: bool) -> Result<(Unit, u64, bool, Vec<&'static [u8]>, Option<bool>), Gnu> {
    let (mut unit, mut n, mut plus, mut show, mut old) = (Unit::Lines, 10, false, None, false);
    let first = args.first().copied();
    let files = words(args, |a, next| match a[1] {
        b'0'..=b'9' if std::ptr::eq(a, first.unwrap()) => { n = parse(&a[1..])?; old = true; Ok(0) }
        c @ (b'n' | b'c') => {
            let (v, used) = value(a, next)?;
            unit = if c == b'n' { Unit::Lines } else { Unit::Bytes };
            plus = tail && v[..].first() == Some(&b'+');
            n = parse(if plus { &v[1..] } else if tail && v.first() == Some(&b'-') { &v[1..] } else { v })?;
            Ok(used)
        }
        b'q' if a.len() == 2 => { show = Some(false); Ok(0) }
        b'v' if a.len() == 2 => { show = Some(true); Ok(0) }
        _ => Err(Gnu),
    })?;
    if old && tail && args.len() > 2 { return Err(Gnu) }
    Ok((unit, n, plus, files, show))
}

pub fn head(args: &[&'static [u8]]) -> Res {
    let (unit, n, _, names, show) = counts(args, false)?;
    let files = open_all(&names)?;
    if same_as_output(&files) { return Err(Gnu) }
    let mut out = Out::new("head", 1);
    let mut buf = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if show.unwrap_or(files.len() > 1) { heading(&mut out, f, i == 0) }
        let mut left = n;
        while left > 0 {
            buf.clear();
            // Small steps at first: mostly a few lines are wanted.
            if f.read(&mut buf, if unit == Unit::Bytes { left.min(CHUNK as u64) as usize } else if left > 1000 { CHUNK } else { 1 << 14 }) == 0 { break }
            let mut take = buf.len();
            if unit == Unit::Bytes {
                left -= take as u64;
            } else {
                for p in memchr_iter(b'\n', &buf) {
                    left -= 1;
                    if left == 0 { take = p + 1; break }
                }
            }
            out.put(&buf[..take]);
            // What follows in the shell's file goes on where this ended.
            if take < buf.len() && f.fd == 0 && f.regular { f.seek(take as i64 - buf.len() as i64, libc::SEEK_CUR); }
        }
        if f.fd > 2 { unsafe { libc::close(f.fd); } }
    }
    out.flush();
    Ok(0)
}

/// Where the last `n` lines of `b` start; `None` if there are fewer.
fn last_lines(b: &[u8], n: u64) -> Option<usize> {
    let body = b.strip_suffix(b"\n").unwrap_or(b);
    memrchr_iter(b'\n', body).nth(n as usize - 1).map(|p| p + 1)
}

pub fn tail(args: &[&'static [u8]]) -> Res {
    let (unit, n, plus, names, show) = counts(args, true)?;
    if n == 0 { return Err(Gnu) }
    let files = open_all(&names)?;
    if same_as_output(&files) { return Err(Gnu) }
    let mut out = Out::new("tail", 1);
    let mut buf = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if show.unwrap_or(files.len() > 1) { heading(&mut out, f, i == 0) }
        buf.clear();
        if plus {
            let mut skip = n - 1;
            loop {
                buf.clear();
                if f.read(&mut buf, CHUNK) == 0 { break }
                let mut from = 0;
                if skip > 0 && unit == Unit::Bytes {
                    from = skip.min(buf.len() as u64) as usize;
                    skip -= from as u64;
                } else if skip > 0 {
                    from = buf.len();
                    for p in memchr_iter(b'\n', &buf) {
                        skip -= 1;
                        if skip == 0 { from = p + 1; break }
                    }
                }
                out.put(&buf[from..]);
            }
            continue;
        }
        let start = if f.regular { f.seek(0, libc::SEEK_CUR) } else { -1 };
        // Files in /proc say they are empty.
        if start >= 0 && f.size as i64 > start && f.size - start as u64 > CHUNK as u64 {
            let from = if unit == Unit::Bytes {
                (f.size as i64 - n.min(i64::MAX as u64) as i64).max(start)
            } else {
                // Backwards from the end until enough lines are there.
                let (mut end, mut need, mut found) = (f.size as i64, n, start);
                let mut last = true;
                while end > start {
                    let at = (end - (1 << 14)).max(start);
                    buf.clear();
                    f.seek(at, libc::SEEK_SET);
                    while (buf.len() as i64) < end - at { let more = (end - at) as usize - buf.len(); if f.read(&mut buf, more) == 0 { break } }
                    let b = if std::mem::take(&mut last) { buf.strip_suffix(b"\n").unwrap_or(&buf) } else { &buf[..] };
                    let here = memchr_iter(b'\n', b).count() as u64;
                    if here >= need { found = at + memrchr_iter(b'\n', b).nth(need as usize - 1).unwrap() as i64 + 1; break }
                    need -= here;
                    end = at;
                }
                found
            };
            f.seek(from, libc::SEEK_SET);
            loop {
                buf.clear();
                if f.read(&mut buf, CHUNK) == 0 { break }
                out.put(&buf);
            }
            continue;
        }
        let mut full = 1 << 20;
        while f.read(&mut buf, 1 << 16) > 0 {
            // From time to time what can't be in the end any more goes.
            if buf.len() >= full {
                let from = if unit == Unit::Bytes { (buf.len() as u64).checked_sub(n).map(|x| x as usize) } else { last_lines(&buf, n) };
                if let Some(from) = from { buf.drain(..from); }
                full = (buf.len() * 2).max(1 << 20);
            }
        }
        let from = if unit == Unit::Bytes { (buf.len() as u64).saturating_sub(n) as usize } else { last_lines(&buf, n).unwrap_or(0) };
        out.put(&buf[from..]);
    }
    out.flush();
    Ok(0)
}

pub fn wc(args: &[&'static [u8]]) -> Res {
    let (mut lines, mut bytes) = (false, false);
    let names = words(args, |a, _| {
        for c in &a[1..] { match c { b'l' => lines = true, b'c' => bytes = true, _ => return Err(Gnu) } }
        Ok(0)
    })?;
    if !lines && !bytes { return Err(Gnu) }
    let files = open_all(&names)?;
    let one = !(lines && bytes);
    let width = if files.len() == 1 && one { 1 } else {
        let sum: u64 = files.iter().filter(|f| f.regular).map(|f| f.size).sum();
        digits(sum).max(if files.iter().all(|f| f.regular) { 1 } else { 7 })
    };
    let mut out = Out::new("wc", 1);
    let mut buf = Vec::new();
    let mut line = |l: u64, c: u64, name: &[u8]| {
        if lines { number(&mut out.buf, l, width) }
        if lines && bytes { out.buf.push(b' ') }
        if bytes { number(&mut out.buf, c, width) }
        if !names.is_empty() { out.buf.push(b' '); out.put(name) }
        out.byte(b'\n');
    };
    let mut total = (0, 0);
    for f in &files {
        let (mut l, mut c) = (0u64, 0u64);
        let at = if !lines && f.regular && f.size % 4096 != 0 { f.seek(0, libc::SEEK_CUR) } else { -1 };
        if at >= 0 {
            c = f.size.saturating_sub(at as u64);
        } else {
            loop {
                buf.clear();
                let n = f.read(&mut buf, CHUNK);
                if n == 0 { break }
                c += n as u64;
                if lines { l += memchr_iter(b'\n', &buf).count() as u64 }
            }
        }
        total = (total.0 + l, total.1 + c);
        line(l, c, f.name);
    }
    if files.len() > 1 { line(total.0, total.1, b"total") }
    out.flush();
    Ok(0)
}

/// `1-200`, `3,5-`, `-7` as merged ranges from 0, ends excluded.
fn list(v: &[u8]) -> Result<Vec<(usize, usize)>, Gnu> {
    let mut r = Vec::new();
    for part in v.split(|b| *b == b',') {
        let pos = |b: &[u8]| parse(b).and_then(|n| if n == 0 { Err(Gnu) } else { Ok(n as usize) });
        r.push(match memchr(b'-', part) {
            None => { let n = pos(part)?; (n - 1, n) }
            Some(_) if part.len() == 1 => return Err(Gnu),
            Some(i) => {
                let a = if i == 0 { 1 } else { pos(&part[..i])? };
                let b = if i + 1 == part.len() { usize::MAX } else { pos(&part[i + 1..])? };
                if a > b { return Err(Gnu) }
                (a - 1, b)
            }
        });
    }
    r.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (a, b) in r {
        match merged.last_mut() { Some(l) if a <= l.1 => l.1 = l.1.max(b), _ => merged.push((a, b)) }
    }
    Ok(merged)
}

pub fn cut(args: &[&'static [u8]]) -> Res {
    let (mut chars, mut fields, mut by, mut only) = (None, None, None, false);
    let names = words(args, |a, next| {
        if a == b"-s" { only = true; return Ok(0) }
        let (v, used) = value(a, next)?;
        match a[1] {
            b'c' | b'b' if chars.is_none() => chars = Some(list(v)?),
            b'f' if fields.is_none() => fields = Some(list(v)?),
            b'd' if v.len() == 1 => by = Some(v[0]),
            _ => return Err(Gnu),
        }
        Ok(used)
    })?;
    if chars.is_some() == fields.is_some() || (chars.is_some() && (by.is_some() || only)) || by == Some(b'\n') { return Err(Gnu) }
    let by = by.unwrap_or(b'\t');
    let files = open_all(&names)?;
    if same_as_output(&files) { return Err(Gnu) }
    let mut out = Out::new("cut", 1);
    let mut buf: Vec<u8> = Vec::new();
    let mut ends = Vec::new();
    let mut one = |out: &mut Out, l: &[u8]| {
        if let Some(r) = &chars {
            for &(a, b) in r { if a < l.len() { out.put(&l[a..b.min(l.len())]) } }
        } else {
            ends.clear();
            // No further than the last field asked for; the end after that one doesn't matter.
            let most = fields.as_ref().unwrap().last().unwrap().1;
            ends.extend(l.iter().enumerate().filter(|(_, b)| **b == by).map(|(i, _)| i).take(most));
            if ends.is_empty() {
                if only { return }
                out.put(l);
            } else {
                if ends.len() < most { ends.push(l.len()) }
                let mut some = false;
                for &(a, b) in fields.as_ref().unwrap() {
                    if a >= ends.len() { break }
                    if some { out.byte(by) }
                    some = true;
                    out.put(&l[if a == 0 { 0 } else { ends[a - 1] + 1 }..ends[b.min(ends.len()) - 1]]);
                }
            }
        }
        out.byte(b'\n');
    };
    for f in &files {
        buf.clear();
        loop {
            let old = buf.len();
            if f.read(&mut buf, CHUNK) == 0 { break }
            let Some(last) = memrchr(b'\n', &buf[old..]).map(|p| old + p) else { continue };
            for l in Lines(&buf[..last + 1]) { one(&mut out, l) }
            buf.drain(..last + 1);
        }
        if !buf.is_empty() { one(&mut out, &buf) }
    }
    out.flush();
    Ok(0)
}

/// The lines of a text that ends with a newline.
struct Lines<'a>(&'a [u8]);

impl<'a> Iterator for Lines<'a> {
    type Item = &'a [u8];
    #[inline]
    fn next(&mut self) -> Option<&'a [u8]> {
        let n = memchr(b'\n', self.0)?;
        let l = &self.0[..n];
        self.0 = &self.0[n + 1..];
        Some(l)
    }
}

pub fn nl(args: &[&'static [u8]]) -> Res {
    let (mut all, mut n) = (false, 1);
    let names = words(args, |a, next| {
        let (v, used) = value(a, next)?;
        match (a[1], v) { (b'b', b"a") => all = true, (b'b', b"t") => all = false, (b'v', v) => n = parse(v)?, _ => return Err(Gnu) }
        Ok(used)
    })?;
    let files = open_all(&names)?;
    if same_as_output(&files) { return Err(Gnu) }
    let mut out = Out::new("nl", 1);
    let mut buf: Vec<u8> = Vec::new();
    let from = n;
    let mut body = true;
    let mut one = |out: &mut Out, l: &[u8]| {
        // Lines of just \:\:\: and so on start a new part of a page.
        if matches!(l, b"\\:\\:\\:" | b"\\:\\:" | b"\\:") {
            body = l.len() == 4;
            n = from;
            return out.byte(b'\n');
        }
        if body && (all || !l.is_empty()) {
            number(&mut out.buf, n, 6);
            out.buf.push(b'\t');
            n += 1;
        } else {
            out.put(b"       ");
        }
        out.put(l);
        out.byte(b'\n');
    };
    for f in &files {
        buf.clear();
        loop {
            let old = buf.len();
            if f.read(&mut buf, CHUNK) == 0 { break }
            let Some(last) = memrchr(b'\n', &buf[old..]).map(|p| old + p) else { continue };
            for l in Lines(&buf[..last + 1]) { one(&mut out, l) }
            buf.drain(..last + 1);
        }
        if !buf.is_empty() { one(&mut out, &buf) }
    }
    out.flush();
    Ok(0)
}

pub fn uniq(args: &[&'static [u8]]) -> Res {
    let (mut count, mut twice, mut once) = (false, false, false);
    let names = words(args, |a, _| {
        for c in &a[1..] { match c { b'c' => count = true, b'd' => twice = true, b'u' => once = true, _ => return Err(Gnu) } }
        Ok(0)
    })?;
    if names.len() > 1 { return Err(Gnu) }
    let f = &open_all(&names)?[0];
    let mut out = Out::new("uniq", 1);
    let mut print = |l: &[u8], n: u64| {
        if (twice && n < 2) || (once && n > 1) { return }
        if count { number(&mut out.buf, n, 7); out.buf.push(b' ') }
        out.put(l);
        out.byte(b'\n');
    };
    let (mut buf, mut last, mut n): (Vec<u8>, Vec<u8>, u64) = (Vec::new(), Vec::new(), 0);
    let mut one = |l: &[u8]| {
        if n > 0 && l == last { n += 1; return }
        if n > 0 { print(&last, n) }
        last.clear();
        last.extend_from_slice(l);
        n = 1;
    };
    loop {
        let old = buf.len();
        if f.read(&mut buf, CHUNK) == 0 { break }
        let Some(end) = memrchr(b'\n', &buf[old..]).map(|p| old + p) else { continue };
        for l in Lines(&buf[..end + 1]) { one(l) }
        buf.drain(..end + 1);
    }
    if !buf.is_empty() { one(&buf) }
    if n > 0 { print(&last, n) }
    out.flush();
    Ok(0)
}
