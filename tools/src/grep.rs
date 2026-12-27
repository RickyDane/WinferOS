use crate::opts::{self, L, usage};
use crate::re::{Opts, Re, Whole};
use crate::util::*;
use crate::walk::{self, Glob, Mark, Node, Piece, Work};
use memchr::{memchr, memchr_iter, memrchr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq)]
enum Binary { Say, Text, Skip }

#[derive(Clone, Copy, PartialEq)]
enum List { No, With, Without }

/// The colours of `--color`, as in GREP_COLORS.
struct Colors { on: bool, selected: Vec<u8>, context: Vec<u8>, hit: Vec<u8>, context_hit: Vec<u8>, name: Vec<u8>, line: Vec<u8>, byte: Vec<u8>, sep: Vec<u8>, reverse: bool, no_erase: bool }

impl Colors {
    fn new(on: bool) -> Colors {
        let c = |s: &str| s.as_bytes().to_vec();
        let mut k = Colors { on, selected: c(""), context: c(""), hit: c("01;31"), context_hit: c("01;31"), name: c("35"), line: c("32"), byte: c("32"), sep: c("36"), reverse: false, no_erase: false };
        if !on { return k }
        // The old name for the colour of what fits.
        let old = var("GREP_COLOR").filter(|v| v.iter().all(|b| b.is_ascii_digit() || *b == b';'));
        let (mut hit, mut context) = (old.is_some(), old.is_some());
        if let Some(v) = old { (k.hit, k.context_hit) = (v.to_vec(), v.to_vec()) }
        for part in var("GREP_COLORS").unwrap_or(b"").split(|b| *b == b':') {
            let (name, v) = part.split_at(memchr(b'=', part).unwrap_or(part.len()));
            let v = v.get(1..).unwrap_or(b"").to_vec();
            if !v.iter().all(|b| b.is_ascii_digit() || *b == b';') { break }
            hit &= !matches!(name, b"mt" | b"ms");
            context &= !matches!(name, b"mt" | b"mc");
            match name {
                b"mt" => { k.hit = v.clone(); k.context_hit = v }
                b"ms" => k.hit = v, b"mc" => k.context_hit = v, b"sl" => k.selected = v, b"cx" => k.context = v,
                b"fn" => k.name = v, b"ln" => k.line = v, b"bn" => k.byte = v, b"se" => k.sep = v,
                b"rv" => k.reverse = true, b"ne" => k.no_erase = true, _ => {}
            }
        }
        if let Some(v) = old && (hit || context) { let v = String::from_utf8_lossy(v); warn(format!("warning: GREP_COLOR='{v}' is deprecated; use GREP_COLORS='mt={v}'")) }
        k
    }
    fn start(&self, c: &[u8], out: &mut Vec<u8>) {
        if !self.on || c.is_empty() { return }
        out.extend_from_slice(b"\x1b[");
        out.extend_from_slice(c);
        out.extend_from_slice(if self.no_erase { b"m" } else { b"m\x1b[K" });
    }
    fn end(&self, c: &[u8], out: &mut Vec<u8>) {
        if self.on && !c.is_empty() { out.extend_from_slice(if self.no_erase { b"\x1b[m" } else { b"\x1b[m\x1b[K" }) }
    }
    fn put(&self, c: &[u8], t: &[u8], out: &mut Vec<u8>) {
        self.start(c, out);
        out.extend_from_slice(t);
        self.end(c, out);
    }
}

struct Job {
    re: Re,
    /// What ends a line: a newline, or a zero byte (`-z`).
    eol: u8,
    invert: bool,
    count: bool,
    list: List,
    quiet: bool,
    only: bool,
    numbers: bool,
    bytes: bool,
    names: bool,
    /// A zero byte behind names.
    null: bool,
    tabs: bool,
    silent: bool,
    /// Lines around are wanted; if none, groups are still separated.
    context: bool,
    before: usize,
    after: usize,
    most: u64,
    binary: Binary,
    utf8: bool,
    colors: Colors,
    separator: Vec<u8>,
    by_line: bool,
    label: &'static [u8],
    /// Follow links in folders, too.
    follow: bool,
    /// `--include` (true) and `--exclude`, in their order.
    files: Vec<(Glob, bool)>,
    exclude_dir: Vec<Glob>,
    /// Standard output, if it is a file.
    output: Option<(u64, u64)>,
    found: AtomicBool,
    failed: AtomicBool,
}

pub struct Local {
    re: Re,
    text: Vec<u8>,
    dir: Vec<u8>,
}

/// GNU reads that much at once; from the piece with the first zero byte on a file is binary.
const GNU_BUFFER: usize = 96 << 10;

/// Where a search in one file is.
#[derive(Default)]
struct At {
    /// Lines before `counted`.
    lines: u64,
    counted: usize,
    /// Bytes that aren't in the text any more.
    base: u64,
    /// Behind the last line taken.
    behind: u64,
    /// End of what was printed last.
    printed: usize,
    any: bool,
    /// Lines still to print behind a match.
    trail: usize,
    selected: u64,
    bad_text: bool,
    /// Lines that weren't printed were dropped behind `printed`.
    gap: bool,
    /// How wide numbers are with -T.
    width: usize,
}

/// Whether the name is one that `--include` and `--exclude` leave out; on the command line they may fit a part of it.
fn left_out(rules: &[(Glob, bool)], name: &[u8], parts: bool) -> bool {
    let Some(first) = rules.first() else { return false };
    match rules.iter().rev().find(|r| fits(&r.0, name, parts)) { Some(r) => !r.1, None => first.1 }
}

fn fits(g: &Glob, name: &[u8], parts: bool) -> bool {
    g.fits(name) || (parts && memchr_iter(b'/', name).any(|i| name.get(i + 1).is_some_and(|c| *c != b'/') && g.fits(&name[i + 1..])))
}

impl Job {
    fn next(&self, re: &mut Re, b: &[u8], at: usize, stop: usize) -> Option<(usize, usize)> {
        if self.eol == b'\n' { return re.find(b, at, stop) }
        let mut at = at;
        loop {
            let s = memrchr(0, &b[..at]).map_or(0, |i| i + 1);
            let e = memchr(0, &b[at..stop]).map_or(stop, |i| at + i);
            if let Some(m) = re.find(&b[s..e], at - s, e - s) { return Some((s + m.0, s + m.1)) }
            if e + 1 >= stop { return None }
            at = e + 1;
        }
    }

    fn put_name(&self, name: &[u8], sep: u8, out: &mut Vec<u8>) {
        self.colors.put(&self.colors.name, name, out);
        if self.null { out.push(0) } else { self.colors.put(&self.colors.sep, &[sep], out) }
    }

    fn head(&self, a: &mut At, b: &[u8], name: &[u8], start: usize, len: usize, sep: u8, out: &mut Vec<u8>) {
        if self.names { self.put_name(name, sep, out) }
        let width = a.width;
        if self.numbers {
            a.lines += memchr_iter(self.eol, &b[a.counted..start]).count() as u64;
            a.counted = start;
            self.colors.start(&self.colors.line, out);
            number(out, a.lines + 1, width);
            self.colors.end(&self.colors.line, out);
            self.colors.put(&self.colors.sep, &[sep], out);
        }
        if self.bytes {
            self.colors.start(&self.colors.byte, out);
            number(out, a.base + start as u64, width);
            self.colors.end(&self.colors.byte, out);
            self.colors.put(&self.colors.sep, &[sep], out);
        }
        if self.tabs && (self.names || self.numbers || self.bytes) && len > 0 { out.push(b'\t') }
    }

    /// False if the text isn't valid: then GNU leaves it out and calls the file binary.
    fn valid(&self, a: &mut At, t: &[u8]) -> bool {
        let ok = !self.utf8 || self.binary == Binary::Text || t.is_ascii() || std::str::from_utf8(t).is_ok();
        if !ok { a.bad_text = true }
        ok
    }

    /// Prints a line, or with `-o` what fits in it. `m` is its first match, if that's known.
    fn line(&self, re: &mut Re, a: &mut At, b: &[u8], name: &[u8], start: usize, end: usize, sep: u8, m: Option<(usize, usize)>, p: &mut Piece) {
        let stop = if b[end - 1] == self.eol { end - 1 } else { end };
        let hits = (sep == b':') != self.invert;
        let c = &self.colors;
        if self.only {
            if hits {
                let mut m = m.or_else(|| self.next(re, b, start, stop));
                while let Some((s, e)) = m {
                    if e > s && self.valid(a, &b[s..e]) {
                        self.head(a, b, name, s, e - s, sep, &mut p.text);
                        c.put(if sep == b':' { &c.hit } else { &c.context_hit }, &b[s..e], &mut p.text);
                        p.text.push(self.eol);
                    }
                    let next = if e > s { e } else { e + 1 };
                    m = if next < stop { self.next(re, b, next, stop) } else { None };
                }
            }
            a.printed = end;
            a.gap = false;
            return;
        }
        if !self.valid(a, &b[start..end]) { return }
        self.head(a, b, name, start, stop - start, sep, &mut p.text);
        let mut from = start;
        if c.on {
            let line = if (sep == b':') != (self.invert && c.reverse) { &c.selected } else { &c.context };
            let hit = if sep == b':' { &c.hit } else { &c.context_hit };
            if hits && !hit.is_empty() {
                let mut at = start;
                while at < stop {
                    let Some((s, e)) = self.next(re, b, at, stop).filter(|m| m.0 < stop) else { break };
                    if e == s { at = s + 1; continue }
                    c.start(line, &mut p.text);
                    p.text.extend_from_slice(&b[from..s]);
                    c.put(hit, &b[s..e], &mut p.text);
                    at = e;
                    from = e;
                }
            }
            if !line.is_empty() {
                let tail = if stop > from && b[stop - 1] == b'\r' { stop - 1 } else { stop };
                if tail > from { c.put(line, &b[from..tail], &mut p.text); from = tail }
            }
        }
        p.text.extend_from_slice(&b[from..end]);
        if b[end - 1] != self.eol { p.text.push(self.eol) }
        // Not behind a line that was left out: GNU doesn't, either.
        a.printed = end;
        a.gap = false;
    }

    /// The lines behind the last match that belong to it, up to `stop`.
    fn trailing(&self, re: &mut Re, a: &mut At, b: &[u8], name: &[u8], stop: usize, p: &mut Piece) {
        while a.trail > 0 && a.printed < stop {
            let end = memchr(self.eol, &b[a.printed..stop]).map_or(stop, |i| a.printed + i + 1);
            let start = a.printed;
            self.line(re, a, b, name, start, end, b'-', None, p);
            if a.printed < end { a.printed = end }
            a.trail -= 1;
        }
    }

    /// Takes in a line that is wanted; false if that was the last one needed.
    fn select(&self, re: &mut Re, a: &mut At, b: &[u8], name: &[u8], start: usize, end: usize, m: Option<(usize, usize)>, p: &mut Piece) -> bool {
        a.selected += 1;
        a.behind = a.base + end as u64;
        if self.quiet || self.list != List::No { return false }
        if !self.count {
            if self.context {
                // (Not yet the last one of `-m` as far as these lines are concerned.)
                a.selected -= 1;
                self.trailing(re, a, b, name, start, p);
                a.selected += 1;
                let mut from = start;
                for _ in 0..self.before {
                    if from <= a.printed { break }
                    from = memrchr(self.eol, &b[a.printed..from - 1]).map_or(a.printed, |i| a.printed + i + 1);
                }
                // A gap to what was printed before, in this file or in another one.
                if !a.any { p.mark(Mark::Separator) } else if from > a.printed || a.gap { p.text.extend_from_slice(&self.separator) }
                a.any = true;
                while from < start {
                    let e = from + memchr(self.eol, &b[from..start]).unwrap() + 1;
                    self.line(re, a, b, name, from, e, b'-', None, p);
                    from = e;
                }
            }
            self.line(re, a, b, name, start, end, b':', m, p);
            // The next group is separated from this one, even if nothing of it could be seen.
            if self.context && self.only { p.mark(Mark::Used) }
            a.trail = self.after;
        }
        a.selected < self.most
    }

    /// Searches the whole lines of `b[from..]`; false if nothing more is needed.
    fn scan(&self, re: &mut Re, a: &mut At, b: &[u8], from: usize, name: &[u8], p: &mut Piece) -> bool {
        re.new_text();
        let mut at = from;
        if a.selected < self.most {
            'all: while at < b.len() {
                let m = self.next(re, b, at, b.len()).filter(|m| m.0 < b.len() || b[b.len() - 1] != self.eol);
                let (start, end) = match m {
                    Some(m) => (memrchr(self.eol, &b[at..m.0]).map_or(at, |i| at + i + 1), memchr(self.eol, &b[m.1..]).map_or(b.len(), |i| m.1 + i + 1)),
                    None => (b.len(), b.len()),
                };
                if self.invert {
                    let region = at;
                    while at < start {
                        // Lines next to each other are one group, even if one was left out as broken text.
                        if at > region { a.printed = a.printed.max(at); a.gap = false }
                        let e = memchr(self.eol, &b[at..start]).map_or(start, |i| at + i + 1);
                        if !self.select(re, a, b, name, at, e, None, p) { break 'all }
                        at = e;
                    }
                } else if m.is_some() && !self.select(re, a, b, name, start, end, m, p) {
                    break 'all;
                }
                at = end;
            }
        }
        if self.quiet || self.list != List::No { return a.selected == 0 }
        if self.context && !self.count { self.trailing(re, a, b, name, b.len(), p) }
        a.selected < self.most || (self.context && !self.count && a.trail > 0)
    }

    /// Everything about one file whose text is known. How far it was needed.
    fn text(&self, re: &mut Re, b: &mut [u8], name: &[u8], p: &mut Piece) -> At {
        // As wide as the size of the file.
        let width = if self.tabs { (b.len() + self.numbers as usize).checked_ilog10().unwrap_or(0) as usize + 1 } else { 0 };
        let mut a = At { width, ..At::default() };
        let mut zero = if self.binary == Binary::Text || self.eol == 0 { None } else { memchr(0, b) };
        let mut go = true;
        let mut from = 0;
        if let Some(z) = zero {
            // The pieces before that one still count as text.
            if z >= GNU_BUFFER {
                from = memrchr(b'\n', &b[..z / GNU_BUFFER * GNU_BUFFER]).map_or(0, |i| i + 1);
                go = self.scan(re, &mut a, &b[..from], 0, name, p);
                a.trail = 0;
                if !go { zero = None }
            }
        }
        let mut say = false;
        if zero.is_some() {
            if self.binary == Binary::Skip { a.selected = 0 } else {
                // Zero bytes end lines there.
                if self.count {
                    for c in &mut b[from..] { if *c == 0 { *c = b'\n' } }
                    self.scan(re, &mut a, b, from, name, p);
                } else {
                    say = if re.plain && !self.invert { from < b.len() && re.find(b, from, b.len()).is_some() } else { self.first_binary(re, &b[from..]) };
                    a.selected += say as u64;
                }
            }
        } else if go {
            self.scan(re, &mut a, b, from, name, p);
        }
        self.finish(&a, say, name, p);
        a
    }

    /// The same for a file with zero bytes, a piece at a time.
    fn first_binary(&self, re: &mut Re, b: &[u8]) -> bool {
        let mut part = Vec::new();
        let mut at = 0;
        while at < b.len() {
            let least = (at + (1 << 17)).min(b.len());
            let end = memchr::memchr2(0, b'\n', &b[least..]).map_or(b.len(), |i| least + i + 1);
            part.clear();
            part.extend(b[at..end].iter().map(|c| if *c == 0 { b'\n' } else { *c }));
            if self.first(re, &part, 0) { return true }
            at = end;
        }
        false
    }

    /// Whether any line is wanted.
    fn first(&self, re: &mut Re, b: &[u8], from: usize) -> bool {
        re.new_text();
        let mut at = from;
        while at < b.len() {
            let Some(m) = re.find(b, at, b.len()).filter(|m| m.0 < b.len() || !b.ends_with(b"\n")) else { return self.invert };
            if !self.invert { return true }
            if memrchr(b'\n', &b[at..m.0]).is_some() { return true }
            at = memchr(b'\n', &b[m.1..]).map_or(b.len(), |i| m.1 + i + 1);
        }
        false
    }

    fn finish(&self, a: &At, say: bool, name: &[u8], p: &mut Piece) {
        if a.selected > 0 { self.found.store(true, Relaxed) }
        if self.quiet { if a.selected > 0 { exit(0) } return }
        if self.list != List::No {
            if (a.selected > 0) == (self.list == List::With) {
                self.colors.put(&self.colors.name, name, &mut p.text);
                p.text.push(if self.null { 0 } else { b'\n' });
            }
            return;
        }
        if self.count {
            if self.names { self.put_name(name, b':', &mut p.text) }
            number(&mut p.text, a.selected, 0);
            p.text.push(b'\n');
            return;
        }
        if !(say || a.bad_text) { return }
        // GNU separates the next group from this one, although nothing was printed.
        if self.context && a.selected > 0 { p.mark(Mark::Used) }
        if self.binary == Binary::Say { self.say(name, b"binary file matches", p) }
    }

    fn say(&self, name: &[u8], what: &[u8], p: &mut Piece) {
        p.mark(Mark::Error([prog(), b": ", name, b": ", what, b"\n"].concat()));
    }

    fn fail(&self, name: &[u8], e: i32, p: &mut Piece) {
        self.failed.store(true, Relaxed);
        if !self.silent { self.say(name, error_text(e).as_bytes(), p) }
    }

    /// One file by its name, printed as `name`.
    fn file(&self, l: &mut Local, path: &[u8], name: &[u8], p: &mut Piece) {
        let fd = match open(path) { Ok(fd) => fd, Err(e) => return self.fail(name, e, p) };
        self.opened(l, fd, name, p);
        unsafe { libc::close(fd) };
    }

    fn opened(&self, l: &mut Local, fd: i32, name: &[u8], p: &mut Piece) {
        let st = match stat_of(fd) { Ok(st) => st, Err(e) => return self.fail(name, e, p) };
        if self.output == Some(walk::id(&st)) && !self.quiet && self.list == List::No && self.most > 1 {
            self.failed.store(true, Relaxed);
            return if self.silent {} else { self.say(name, b"input file is also the output", p) };
        }
        let regular = is(&st, libc::S_IFREG);
        // Standard input may have been read in part, and the next command goes on where this one ends.
        let begin = if fd == 0 && regular { unsafe { libc::lseek(0, 0, libc::SEEK_CUR) }.max(0) } else { 0 };
        let size = (st.st_size as usize).saturating_sub(begin as usize);
        let mut mapped = None;
        if regular && begin == 0 && size > 16 << 20 {
            // A private view: changes to it stay here.
            let m = unsafe { libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_NORESERVE, fd, 0) };
            if m != libc::MAP_FAILED {
                unsafe { libc::madvise(m, size, libc::MADV_SEQUENTIAL) };
                mapped = Some(m);
            }
        }
        let a = if let Some(m) = mapped {
            let a = self.text(&mut l.re, unsafe { std::slice::from_raw_parts_mut(m.cast(), size) }, name, p);
            unsafe { libc::munmap(m, size) };
            a
        } else {
            l.text.clear();
            l.text.reserve(size + 1);
            loop {
                let room = l.text.capacity() - l.text.len();
                if room == 0 { l.text.reserve(1 << 16); continue }
                let n = unsafe { libc::read(fd, l.text.as_mut_ptr().add(l.text.len()).cast(), room) };
                if n < 0 {
                    if errno() == libc::EINTR { continue }
                    self.fail(name, errno(), p);
                    // It counts as a file without a match.
                    if !self.quiet && (self.count || self.list != List::No) { self.finish(&At::default(), false, name, p) }
                    return;
                }
                if n == 0 { break }
                unsafe { l.text.set_len(l.text.len() + n as usize) };
                // The size was right: that spares the read that says "end".
                if regular && l.text.len() == size && size > 0 { break }
            }
            let mut b = std::mem::take(&mut l.text);
            let a = self.text(&mut l.re, &mut b, name, p);
            l.text = b;
            a
        };
        if fd == 0 && regular {
            if a.selected >= self.most { unsafe { libc::lseek(0, begin + a.behind as libc::off_t, libc::SEEK_SET) }; } else { unsafe { libc::lseek(0, 0, libc::SEEK_END) }; }
        }
    }

    /// A pipe: search what is there, keep only what may still be needed.
    fn stream(&self, l: &mut Local, f: &In, name: &[u8], printed: &mut bool, out: &mut Out) {
        let mut b: Vec<u8> = Vec::with_capacity(1 << 17);
        let (mut a, mut p) = (At { width: if self.tabs { 19 } else { 0 }, ..At::default() }, Piece::default());
        let (mut from, mut say, mut binary) = (0, false, false);
        let mut end_seen;
        loop {
            let old = b.len();
            let n = match f.read(&mut b, 1 << 16) { Ok(n) => n, Err(e) => { self.fail(name, e, &mut p); 0 } };
            end_seen = n == 0;
            if self.binary != Binary::Text && self.eol != 0 && !binary && memchr(0, &b[old..]).is_some() {
                binary = true;
                if self.binary == Binary::Skip { a.selected = 0; break }
            }
            if binary { for c in &mut b[from..] { if *c == 0 { *c = b'\n' } } }
            let end = if n == 0 { b.len() } else { memrchr(self.eol, &b[old..]).map_or(0, |i| old + i + 1) };
            if end > from {
                if binary && !self.count && !self.quiet && self.list == List::No {
                    if self.first(&mut l.re, &b[..end], from) { say = true; a.selected += 1; break }
                    from = end;
                } else {
                    let more = self.scan(&mut l.re, &mut a, &b[..end], from, name, &mut p);
                    from = end;
                    self.print(&mut p, printed, out);
                    if self.by_line { out.flush() }
                    if !more { break }
                }
            }
            if n == 0 { break }
            // Lines that may be printed in front of a later match stay.
            let mut keep = from;
            for _ in 0..self.before {
                if keep <= a.printed { break }
                keep = memrchr(self.eol, &b[a.printed..keep - 1]).map_or(a.printed, |i| a.printed + i + 1);
            }
            if keep > 1 << 15 {
                if self.numbers && a.counted < keep { a.lines += memchr_iter(self.eol, &b[a.counted..keep]).count() as u64; a.counted = keep }
                b.drain(..keep);
                a.base += keep as u64;
                from -= keep;
                a.counted = a.counted.saturating_sub(keep);
                if a.printed < keep { a.gap = true }
                a.printed = a.printed.saturating_sub(keep);
            }
        }
        self.finish(&a, say, name, &mut p);
        self.print(&mut p, printed, out);
        // Whoever writes into the pipe isn't to notice that enough was known early, as with GNU's.
        if !end_seen && a.selected < self.most {
            out.flush();
            loop { b.clear(); if !matches!(f.read(&mut b, 1 << 16), Ok(1..)) { break } }
        }
    }

    fn print(&self, p: &mut Piece, printed: &mut bool, out: &mut Out) {
        let mut at = 0;
        for (to, m) in p.marks.drain(..) {
            if to > at { out.put(&p.text[at..to]); *printed = true }
            at = to;
            match m {
                Mark::Error(e) => { out.flush(); say(&e) }
                Mark::Separator => if *printed { out.put(&self.separator) },
                Mark::Used => *printed = true,
                Mark::Node(_) => {}
            }
        }
        if p.text.len() > at { out.put(&p.text[at..]); *printed = true }
        p.text.clear();
    }

    /// The name standard input goes by.
    const STDIN: usize = usize::MAX;
}

impl Work for Job {
    type Local = Local;
    fn local(&self) -> Local {
        Local { re: self.re.clone(), text: Vec::new(), dir: Vec::new() }
    }
    fn separator(&self) -> &[u8] {
        &self.separator
    }
    fn run(&self, l: &mut Local, n: &Node, p: &mut Piece) {
        if n.depth == Job::STDIN { return self.opened(l, 0, self.label, p) }
        if !n.files.is_empty() {
            for f in &n.files {
                let path = walk::join(&n.path, f);
                self.file(l, &path, &path, p);
            }
            return;
        }
        let mut above = n.above.clone();
        if self.follow {
            let own = match walk::stat(if n.path.is_empty() { b"." } else { &n.path }) { Ok(s) => walk::id(&s), Err(e) => return self.fail(&n.path, e, p) };
            if above.contains(&own) { return if !self.silent { self.say(&n.path, b"warning: recursive directory loop", p) } }
            above.push(own);
        }
        let found = match walk::entries(&n.path, &mut l.dir) { Ok(f) => f, Err(e) => return self.fail(if n.path.is_empty() { b"." } else { &n.path }, e, p) };
        let mut files = Vec::new();
        for mut e in found {
            if self.follow && e.kind == libc::DT_LNK {
                match walk::stat(&walk::join(&n.path, &e.name)) {
                    Ok(st) => e.kind = walk::kind(&st),
                    // Reported when it can't be opened.
                    Err(_) => e.kind = libc::DT_REG,
                }
            }
            if e.kind == libc::DT_DIR {
                if self.exclude_dir.iter().any(|g| g.fits(&e.name)) { continue }
                if !files.is_empty() { p.mark(Mark::Node(Node::new(n.path.clone(), 0, std::mem::take(&mut files)))) }
                p.mark(Mark::Node(Node::below(walk::join(&n.path, &e.name), n.depth + 1, Vec::new(), above.clone())));
            } else if e.kind == libc::DT_REG {
                if left_out(&self.files, &e.name, false) { continue }
                files.push(e.name);
                if files.len() == 16 { p.mark(Mark::Node(Node::new(n.path.clone(), 0, std::mem::take(&mut files)))) }
            }
        }
        if !files.is_empty() { p.mark(Mark::Node(Node::new(n.path.clone(), 0, files))) }
    }
}

const GROUP: i32 = L;
const NO_GROUP: i32 = L + 1;
const BINARY: i32 = L + 2;
const COLOR: i32 = L + 3;
const EXCLUDE: i32 = L + 4;
const EXCLUDE_FROM: i32 = L + 5;
const EXCLUDE_DIR: i32 = L + 6;
const INCLUDE: i32 = L + 7;
const LABEL: i32 = L + 8;
const BY_LINE: i32 = L + 9;
const CASE: i32 = L + 10;

const LONG: &[opts::Long] = &[
    ("basic-regexp", 0, 'G' as i32), ("extended-regexp", 0, 'E' as i32), ("fixed-regexp", 0, 'F' as i32), ("fixed-strings", 0, 'F' as i32), ("perl-regexp", 0, 'P' as i32),
    ("after-context", 1, 'A' as i32), ("before-context", 1, 'B' as i32), ("context", 1, 'C' as i32), ("group-separator", 1, GROUP), ("no-group-separator", 0, NO_GROUP),
    ("binary-files", 1, BINARY), ("binary", 0, 'U' as i32), ("byte-offset", 0, 'b' as i32), ("color", 2, COLOR), ("colour", 2, COLOR), ("count", 0, 'c' as i32),
    ("devices", 1, 'D' as i32), ("directories", 1, 'd' as i32), ("exclude", 1, EXCLUDE), ("exclude-from", 1, EXCLUDE_FROM), ("exclude-dir", 1, EXCLUDE_DIR), ("file", 1, 'f' as i32),
    ("files-with-matches", 0, 'l' as i32), ("files-without-match", 0, 'L' as i32), ("include", 1, INCLUDE), ("ignore-case", 0, 'i' as i32), ("no-ignore-case", 0, CASE),
    ("initial-tab", 0, 'T' as i32), ("label", 1, LABEL), ("line-buffered", 0, BY_LINE), ("line-number", 0, 'n' as i32), ("line-regexp", 0, 'x' as i32), ("max-count", 1, 'm' as i32),
    ("no-filename", 0, 'h' as i32), ("no-messages", 0, 's' as i32), ("null", 0, 'Z' as i32), ("null-data", 0, 'z' as i32), ("only-matching", 0, 'o' as i32), ("quiet", 0, 'q' as i32),
    ("recursive", 0, 'r' as i32), ("dereference-recursive", 0, 'R' as i32), ("regexp", 1, 'e' as i32), ("invert-match", 0, 'v' as i32), ("silent", 0, 'q' as i32), ("text", 0, 'a' as i32),
    ("unix-byte-offsets", 0, 'u' as i32), ("with-filename", 0, 'H' as i32), ("word-regexp", 0, 'w' as i32),
];

pub fn grep(args: &[&'static [u8]], kind: Option<u8>) -> i32 {
    let f = opts::read(args, "0123456789A:B:C:D:EFGHILPTUVX:abcd:e:f:hilm:noqRrsuvwxyZz", LONG, 2);
    let utf8 = utf8_locale();
    let mut o = Opts { utf8, ..Opts::default() };
    let (mut kind, mut word, mut whole_line) = (kind.unwrap_or(b'G'), false, false);
    // Folders: b's' skip, b'r' go in, else read (which fails). Devices: skip them?
    let (mut dirs, mut devices, mut follow) = (0, None, false);
    let mut names: Option<bool> = None;
    let mut patterns: Option<Vec<u8>> = None;
    let (mut before, mut after, mut both, mut digits) = (None, None, None, None::<u64>);
    let mut color = false;
    let mut j = Job {
        re: Re::new(&[], true, Whole::No, false, o).unwrap(), eol: b'\n', invert: false, count: false, list: List::No, quiet: false, only: false, numbers: false, bytes: false, names: false, null: false,
        tabs: false, silent: false, context: false, before: 0, after: 0, most: u64::MAX, binary: Binary::Say, utf8, colors: Colors::new(false), separator: b"--\n".to_vec(), by_line: false,
        label: b"(standard input)", follow: false, files: Vec::new(), exclude_dir: Vec::new(), output: None, found: AtomicBool::new(false), failed: AtomicBool::new(false),
    };
    let length = |v: &'static [u8]| match opts::size(v) { Some(n) => n, None => die(2, [v, b": invalid context length argument"].concat()) };
    for (c, v) in f.opts {
        let new = v.is_none();
        let v = v.unwrap_or(b"");
        if let Some(d) = u8::try_from(c).ok().filter(u8::is_ascii_digit) {
            digits = Some(digits.filter(|_| !new).unwrap_or(0).saturating_mul(10).saturating_add((d - b'0') as u64));
            continue;
        }
        if let Some(d) = digits.take() { both = Some(d) }
        match c {
            GROUP => j.separator = [v, b"\n"].concat(),
            NO_GROUP => j.separator.clear(),
            BINARY => j.binary = match v { b"binary" => Binary::Say, b"text" => Binary::Text, b"without-match" => Binary::Skip, _ => die(2, "unknown binary-files type") },
            COLOR => color = match v {
                b"always" | b"yes" | b"force" => true,
                b"never" | b"no" | b"none" => false,
                b"" | b"auto" | b"tty" | b"if-tty" => (unsafe { libc::isatty(1) }) == 1 && var("TERM").is_some_and(|t| t != b"dumb"),
                _ => usage(2),
            },
            EXCLUDE | INCLUDE => j.files.push((Glob::new(v), c == INCLUDE)),
            EXCLUDE_FROM => {
                let mut b = Vec::new();
                if let Err(e) = input(v).and_then(|f| f.read_all(&mut b)) { die(2, [v, b": ", error_text(e).as_bytes()].concat()) }
                for l in b.split(|c| *c == b'\n').map(<[u8]>::trim_ascii_end).filter(|l| !l.is_empty()) { j.files.push((Glob::new(l), false)) }
            }
            EXCLUDE_DIR => { let end = v.iter().rposition(|c| *c != b'/').map_or(1.min(v.len()), |i| i + 1); j.exclude_dir.push(Glob::new(&v[..end])) }
            LABEL => j.label = v,
            BY_LINE => j.by_line = true,
            CASE => o.icase = false,
            _ => match c as u8 {
                b'A' => after = Some(length(v)), b'B' => before = Some(length(v)), b'C' => both = Some(length(v)),
                b'D' => devices = Some(match v { b"read" => false, b"skip" => true, _ => die(2, "unknown devices method") }),
                b'd' => dirs = opts::word("--directories", v, &[("read", 0), ("recurse", b'r'), ("skip", b's')], 2),
                k @ (b'E' | b'F' | b'G' | b'P') => { if (k == b'P') != (kind == b'P') && kind != b'G' { die(2, "conflicting matchers specified") } kind = k }
                b'X' => kind = match v { b"grep" => b'G', b"egrep" | b"awk" | b"gawk" | b"posixawk" => b'E', b"fgrep" => b'F', b"perl" => b'P', _ => die(2, [b"invalid matcher ", v].concat()) },
                b'H' => names = Some(true), b'h' => names = Some(false), b'I' => j.binary = Binary::Skip, b'T' => j.tabs = true, b'U' => {}
                b'u' => warn("warning: --unix-byte-offsets (-u) is obsolete"),
                b'V' => crate::help::version(),
                b'a' => j.binary = Binary::Text, b'b' => j.bytes = true, b'c' => j.count = true,
                b'e' => { let p = patterns.get_or_insert_default(); p.extend_from_slice(v); p.push(b'\n') }
                b'f' => {
                    let mut b = Vec::new();
                    if let Err(e) = input(v).and_then(|f| f.read_all(&mut b)) { die(2, [v, b": ", error_text(e).as_bytes()].concat()) }
                    if !b.is_empty() && !b.ends_with(b"\n") { b.push(b'\n') }
                    patterns.get_or_insert_default().extend(b);
                }
                b'i' | b'y' => o.icase = true, b'L' => j.list = List::Without, b'l' => j.list = List::With,
                b'm' => j.most = match parse_signed(v) { Some(n) if n >= 0 => n as u64, Some(_) => u64::MAX, None => opts::size(v).unwrap_or_else(|| die(2, "invalid max count")) },
                b'n' => j.numbers = true, b'o' => j.only = true, b'q' => j.quiet = true, b'R' => { dirs = b'r'; follow = true } b'r' => dirs = b'r',
                b's' => j.silent = true, b'v' => j.invert = true, b'w' => word = true, b'x' => whole_line = true, b'Z' => j.null = true, b'z' => j.eol = 0, _ => {}
            },
        }
    }
    if digits.is_some() { both = digits }
    let mut words = f.rest;
    let patterns: &'static [u8] = match patterns { Some(p) => p.leak(), None => { if words.is_empty() { usage(2) } let mut p = words.remove(0).to_vec(); p.push(b'\n'); p.leak() } };
    // (A list of files makes no patterns: nothing fits then.)
    let mut list: Vec<&[u8]> = if patterns.is_empty() { Vec::new() } else { patterns[..patterns.len() - 1].split(|b| *b == b'\n').collect() };
    if list.len() > 1 { let mut seen = std::collections::HashSet::new(); list.retain(|p| seen.insert(*p)) }
    j.context = before.is_some() || after.is_some() || both.is_some();
    let lines = |n: Option<u64>| n.or(both).unwrap_or(0) as usize;
    (j.before, j.after) = (lines(before), lines(after));
    j.colors = Colors::new(color);
    if color && j.separator.len() > 1 { let mut s = Vec::new(); j.colors.put(&j.colors.sep, &j.separator[..j.separator.len() - 1], &mut s); s.push(b'\n'); j.separator = s }
    j.follow = follow;
    walk::set_locale();
    let whole = if whole_line { Whole::Line } else if word { Whole::Word } else { Whole::No };
    if (j.most == 0 || (list.is_empty() && !j.invert) || (list.len() == 1 && list[0].is_empty() && j.invert && whole == Whole::No)) && j.list != List::Without { return 1 }
    o.lines = j.eol == b'\n';
    o.extended = kind == b'E';
    let spans = (j.only || color) && !j.count && j.list == List::No && !j.quiet;
    let re = if kind == b'P' {
        if list.len() > 1 { die(2, "the -P option only supports a single pattern") }
        Re::perl(list.first().copied().unwrap_or(b""), whole, o)
    } else { Re::new(&list, kind == b'F', whole, spans, o) };
    j.re = re.unwrap_or_else(|e| die(2, e));
    for w in &j.re.warnings { warn(format!("warning: {w}")) }
    j.output = output_file();
    let deep = dirs == b'r';
    let mut out = Out::new(2);
    if words.is_empty() { words.push(if deep { b"" } else { b"-" }) }
    let single = words.len() == 1;
    if deep {
        let mut start = Vec::new();
        let mut folder = false;
        for w in &words {
            if *w == b"-" { start.push(Node::new(Vec::new(), Job::STDIN, Vec::new())); continue }
            match walk::stat(if single && w.is_empty() { b"." } else { w }) {
                Ok(st) if is(&st, libc::S_IFDIR) => {
                    folder = true;
                    // A slash at the end counts: `sub/` isn't `sub`.
                    if !w.is_empty() && j.exclude_dir.iter().any(|g| fits(g, w, true)) { continue }
                    start.push(Node::new(w.to_vec(), 0, Vec::new()));
                }
                Ok(st) if devices == Some(true) && !is(&st, libc::S_IFREG) => {}
                // What can't be opened is reported even then.
                r => if r.is_err() || !left_out(&j.files, w, true) || unsafe { libc::access(cstr(w).as_ptr(), libc::R_OK) } != 0 { start.push(Node::new(Vec::new(), 0, vec![w.to_vec()])) },
            }
        }
        j.names = names.unwrap_or(!single || folder);
        walk::run(&j, start, &mut out);
    } else {
        j.names = names.unwrap_or(!single);
        let mut l = j.local();
        l.re = j.re.clone();
        let mut printed = false;
        for w in words {
            let mut p = Piece::default();
            let name = if w == b"-" { j.label } else { w };
            // To leave out a named pipe, it must not wait for who writes into it.
            match if devices == Some(true) { input_at_once(w) } else { input(w) } {
                Ok(f) => {
                    if w != b"-" && !f.dir && left_out(&j.files, w, true) { continue }
                    if w != b"-" && (f.dir && (dirs == b's' || j.exclude_dir.iter().any(|g| fits(g, w, true)))) || w != b"-" && (devices == Some(true) && !f.dir && !f.regular) { continue }
                    if f.regular || f.dir { j.opened(&mut l, f.fd, name, &mut p) } else { j.stream(&mut l, &f, name, &mut printed, &mut out) }
                }
                Err(e) => j.fail(name, e, &mut p),
            }
            j.print(&mut p, &mut printed, &mut out);
            if j.by_line { out.flush() }
        }
    }
    out.flush();
    if j.failed.load(Relaxed) { 2 } else if j.found.load(Relaxed) { 0 } else { 1 }
}
