use crate::opts::{self, L};
use crate::small::{CHUNK, count, heading};
use crate::util::*;
use memchr::{memchr_iter, memrchr_iter};

/// Where the last `n` lines of `b` start; `None` if there are fewer.
fn last_lines(b: &[u8], n: u64, end: u8) -> Option<usize> {
    if n == 0 { return Some(b.len()) }
    let body = b.strip_suffix(&[end]).unwrap_or(b);
    memrchr_iter(end, body).nth(n as usize - 1).map(|p| p + 1)
}

/// Prints the end of one file; what follows is read from there on.
fn last(f: &In, lines: bool, n: u64, plus: bool, end: u8, out: &mut Out) -> Result<(), i32> {
    let mut buf = Vec::new();
    if plus {
        let mut skip = n.saturating_sub(1);
        loop {
            buf.clear();
            if f.read(&mut buf, CHUNK)? == 0 { return Ok(()) }
            let mut from = 0;
            if skip > 0 && !lines {
                from = skip.min(buf.len() as u64) as usize;
                skip -= from as u64;
            } else if skip > 0 {
                from = buf.len();
                for p in memchr_iter(end, &buf) {
                    skip -= 1;
                    if skip == 0 { from = p + 1; break }
                }
            }
            out.put(&buf[from..]);
        }
    }
    let start = if f.regular { f.seek(0, libc::SEEK_CUR) } else { -1 };
    // Files in /proc say they are empty.
    if start >= 0 && f.size as i64 > start && (f.size - start as u64 > CHUNK as u64 || n == 0) {
        let from = if n == 0 { f.size as i64 } else if !lines {
            (f.size as i64 - n.min(i64::MAX as u64) as i64).max(start)
        } else {
            // Backwards from the end until enough lines are there.
            let (mut to, mut need, mut found, mut last) = (f.size as i64, n, start, true);
            while to > start {
                let at = (to - (1 << 14)).max(start);
                buf.clear();
                f.seek(at, libc::SEEK_SET);
                while (buf.len() as i64) < to - at { let more = (to - at) as usize - buf.len(); if f.read(&mut buf, more)? == 0 { break } }
                let b = if std::mem::take(&mut last) { buf.strip_suffix(&[end]).unwrap_or(&buf) } else { &buf[..] };
                let here = memchr_iter(end, b).count() as u64;
                if here >= need { found = at + memrchr_iter(end, b).nth(need as usize - 1).unwrap() as i64 + 1; break }
                need -= here;
                to = at;
            }
            found
        };
        f.seek(from, libc::SEEK_SET);
        loop {
            buf.clear();
            if f.read(&mut buf, CHUNK)? == 0 { return Ok(()) }
            out.put(&buf);
        }
    }
    let mut full = 1 << 20;
    while f.read(&mut buf, 1 << 16)? > 0 {
        // From time to time what can't be in the end any more goes.
        if buf.len() >= full {
            let from = if !lines { (buf.len() as u64).checked_sub(n).map(|x| x as usize) } else { last_lines(&buf, n, end) };
            if let Some(from) = from { buf.drain(..from); }
            full = (buf.len() * 2).max(1 << 20);
        }
    }
    let from = if !lines { (buf.len() as u64).saturating_sub(n) as usize } else { last_lines(&buf, n, end).unwrap_or(0) };
    out.put(&buf[from..]);
    Ok(())
}

struct Followed { name: &'static [u8], file: Option<In>, at: i64, gone: bool }

pub fn tail(args: &[&'static [u8]]) -> i32 {
    let (mut lines, mut n, mut plus, mut show, mut end) = (true, 10, false, None, b'\n');
    let (mut follow, mut by_name, mut retry, mut pid, mut pause) = (false, false, false, Vec::new(), 1.0f64);
    let mut args = args;
    // -5, +5c, -5lf: alone or with one file
    let alone = args.len() == 1 || (args.len() == 2 && !(args[1].len() > 1 && args[1][0] == b'-')) || ((2..=3).contains(&args.len()) && args[1] == b"--");
    if alone && let [sign @ (b'-' | b'+'), a @ ..] = args[0] && (*sign == b'+' || !matches!(a, b"" | b"c")) {
        let d = a.iter().take_while(|b| b.is_ascii_digit()).count();
        let (unit, rest) = match a.get(d) { Some(c @ (b'b' | b'c' | b'l')) => (*c, &a[d + 1..]), _ => (b'l', &a[d..]) };
        if matches!(rest, b"" | b"f") {
            n = parse(&a[..d]).unwrap_or(10).saturating_mul(if unit == b'b' { 512 } else { 1 });
            lines = unit == b'l';
            follow = rest == b"f";
            plus = *sign == b'+';
            args = &args[1..];
        }
    }
    let f = opts::read(args, "c:n:fFqs:vz0123456789", &[("bytes", 1, 'c' as i32), ("follow", 2, L), ("lines", 1, 'n' as i32), ("max-unchanged-stats", 1, L + 1), ("pid", 1, L + 2), ("quiet", 0, 'q' as i32), ("retry", 0, L + 3),
        ("silent", 0, 'q' as i32), ("sleep-interval", 1, 's' as i32), ("verbose", 0, 'v' as i32), ("zero-terminated", 0, 'z' as i32)], 1);
    for (o, v) in f.opts {
        match o {
            99 | 110 => {
                lines = o == 110;
                let v = v.unwrap();
                plus |= v.first() == Some(&b'+');
                n = count(if v.first() == Some(&b'-') { &v[1..] } else { v }, lines);
            }
            102 => follow = true, 70 => { follow = true; by_name = true; retry = true }
            113 => show = Some(false), 118 => show = Some(true), 122 => end = 0,
            115 => pause = std::str::from_utf8(v.unwrap()).ok().and_then(|s| s.parse().ok()).filter(|s: &f64| *s >= 0.0).unwrap_or_else(|| die(1, [b"invalid number of seconds: ", &quote(v.unwrap())[..]].concat())),
            48..=57 => die(1, format!("option used in invalid context -- {}", o as u8 as char)),
            o if o == L => { follow = true; by_name = v.is_some_and(|v| opts::word("--follow", v, &[("descriptor", false), ("name", true)], 1)) }
            o if o == L + 2 => pid.push(parse(v.unwrap()).filter(|p| *p <= i32::MAX as u64).unwrap_or_else(|| die(1, [b"invalid PID: ", &quote(v.unwrap())[..]].concat())) as i32),
            o if o == L + 3 => retry = true,
            _ => {}
        }
    }
    if retry && !follow { warn("warning: --retry ignored; --retry is useful only when following") }
    if !pid.is_empty() && !follow { warn("warning: PID ignored; --pid=PID is useful only when following") }
    let names = if f.rest.is_empty() { vec![&b"-"[..]] } else { f.rest };
    if by_name && names.contains(&&b"-"[..]) { die(1, "cannot follow '-' by name") }
    if n == 0 && !follow && !plus { return 0 }
    let titles = show.unwrap_or(names.len() > 1);
    let (mut out, mut code, mut first) = (Out::new(1), 0, true);
    let mut open = Vec::new();
    for &name in &names {
        let title: &[u8] = if name == b"-" { b"standard input" } else { name };
        let f = match input(name) {
            Ok(f) => f,
            Err(e) => {
                out.warn([b"cannot open ", &quoted(title)[..], b" for reading: ", error_text(e).as_bytes()].concat());
                code = 1;
                if follow && retry { open.push(Followed { name, file: None, at: 0, gone: true }) }
                continue;
            }
        };
        if titles { heading(&mut out, name, &mut first) }
        if let Err(e) = last(&f, lines, n, plus, end, &mut out) {
            out.warn([b"error reading ", &quoted(title)[..], b": ", error_text(e).as_bytes()].concat());
            code = 1;
            if follow { out.warn([&quoted_if(title)[..], b": cannot follow end of this type of file; giving up on this name"].concat()) }
            continue;
        }
        let at = f.seek(0, libc::SEEK_CUR);
        open.push(Followed { name, file: Some(f), at, gone: false });
    }
    out.flush();
    if !follow { return code }
    // A pipe has ended when its end was read.
    open.retain(|f| f.name != b"-" || f.file.as_ref().is_some_and(|f| f.regular));
    if open.is_empty() { if code != 0 { warn("no files remaining") } return code }
    let mut shown = open.last().map(|f| f.name);
    let step = if pause > 0.0 { (pause * 1000.0).clamp(1.0, 100.0) as i32 } else { 10 };
    let mut buf = Vec::new();
    loop {
        let alive = pid.is_empty() || pid.iter().any(|p| unsafe { libc::kill(*p, 0) } == 0 || errno() == libc::EPERM);
        for f in &mut open {
            if by_name {
                let now = input(f.name);
                match now {
                    Err(e) => {
                        if !f.gone { warn([&quoted(f.name)[..], b" has become inaccessible: ", error_text(e).as_bytes()].concat()); f.gone = true; f.file = None }
                        continue;
                    }
                    Ok(g) => if f.file.as_ref().is_none_or(|o| o.ino != g.ino) {
                        warn([&quoted(f.name)[..], if f.gone { b" has appeared;  following new file" } else { b" has been replaced;  following new file" }].concat());
                        f.gone = false;
                        f.at = 0;
                        f.file = Some(g);
                    }
                }
            } else if f.file.is_none() {
                if let Ok(g) = input(f.name) { warn([&quoted(f.name)[..], b" has appeared;  following new file"].concat()); f.gone = false; f.file = Some(g) } else { continue }
            }
            let Some(file) = &f.file else { continue };
            if file.regular && stat_of(file.fd).is_ok_and(|s| (s.st_size as i64) < f.at) {
                warn([&quoted_if(f.name)[..], b": file truncated"].concat());
                file.seek(0, libc::SEEK_SET);
                f.at = 0;
            }
            loop {
                buf.clear();
                match file.read(&mut buf, 1 << 16) { Ok(n) if n > 0 => f.at += n as i64, _ => break }
                if titles && shown != Some(f.name) { heading(&mut out, f.name, &mut first); shown = Some(f.name) }
                out.put(&buf);
            }
        }
        out.flush();
        if !alive { return code }
        // Ends with whoever reads this.
        let mut p = libc::pollfd { fd: 1, events: 0, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, step) } > 0 {
            if p.revents & (libc::POLLERR | libc::POLLHUP) != 0 { return code }
            unsafe { libc::usleep(step as u32 * 1000) };
        }
    }
}
