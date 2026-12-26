use crate::re::{Opts, Re, Whole};
use crate::util::*;
use crate::walk::{self, Glob, Mark, Node, Piece, Work};
use memchr::{memchr, memchr_iter, memrchr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq)]
enum Binary { Say, Text, Skip }

struct Job {
    re: Re,
    invert: bool,
    count: bool,
    list: bool,
    quiet: bool,
    only: bool,
    numbers: bool,
    names: bool,
    silent: bool,
    /// Lines around are wanted; if none, groups are still separated.
    context: bool,
    before: usize,
    after: usize,
    most: u64,
    binary: Binary,
    utf8: bool,
    include: Vec<Glob>,
    exclude: Vec<Glob>,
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
    /// End of what was printed last.
    printed: usize,
    any: bool,
    /// Lines still to print behind a match.
    trail: usize,
    selected: u64,
    bad_text: bool,
    /// Lines that weren't printed were dropped behind `printed`.
    gap: bool,
}

impl Job {
    fn head(&self, a: &mut At, b: &[u8], name: &[u8], start: usize, sep: u8, out: &mut Vec<u8>) {
        if self.names { out.extend_from_slice(name); out.push(sep) }
        if self.numbers {
            a.lines += memchr_iter(b'\n', &b[a.counted..start]).count() as u64;
            a.counted = start;
            number(out, a.lines + 1, 0);
            out.push(sep);
        }
    }

    /// False if the text isn't valid: then GNU leaves it out and calls the file binary.
    fn valid(&self, a: &mut At, t: &[u8]) -> bool {
        let ok = !self.utf8 || self.binary == Binary::Text || t.is_ascii() || std::str::from_utf8(t).is_ok();
        if !ok { a.bad_text = true }
        ok
    }

    fn line(&self, a: &mut At, b: &[u8], name: &[u8], start: usize, end: usize, sep: u8, p: &mut Piece) {
        if self.valid(a, &b[start..end]) {
            self.head(a, b, name, start, sep, &mut p.text);
            p.text.extend_from_slice(&b[start..end]);
            if b[end - 1] != b'\n' { p.text.push(b'\n') }
            // Not behind a line that was left out: GNU doesn't, either.
            a.printed = end;
            a.gap = false;
        }
    }

    /// The lines behind the last match that belong to it, up to `stop`.
    fn trailing(&self, a: &mut At, b: &[u8], name: &[u8], stop: usize, p: &mut Piece) {
        while a.trail > 0 && a.printed < stop {
            let end = memchr(b'\n', &b[a.printed..stop]).map_or(stop, |i| a.printed + i + 1);
            self.line(a, b, name, a.printed, end, b'-', p);
            a.trail -= 1;
        }
    }

    /// Takes in a line that is wanted; false if that was the last one needed.
    fn select(&self, re: &mut Re, a: &mut At, b: &[u8], name: &[u8], start: usize, end: usize, m: Option<(usize, usize)>, p: &mut Piece) -> bool {
        a.selected += 1;
        if self.quiet || self.list { return false }
        if !self.count {
            if self.only {
                let stop = if b[end - 1] == b'\n' { end - 1 } else { end };
                let mut m = m;
                while let Some((s, e)) = m {
                    if e > s && self.valid(a, &b[s..e]) {
                        self.head(a, b, name, s, b':', &mut p.text);
                        p.text.extend_from_slice(&b[s..e]);
                        p.text.push(b'\n');
                    }
                    let next = if e > s { e } else { e + 1 };
                    m = if next < stop { re.find(b, next, stop) } else { None };
                }
            } else {
                if self.context {
                    self.trailing(a, b, name, start, p);
                    let mut from = start;
                    for _ in 0..self.before {
                        if from <= a.printed { break }
                        from = memrchr(b'\n', &b[a.printed..from - 1]).map_or(a.printed, |i| a.printed + i + 1);
                    }
                    // A gap to what was printed before, in this file or in another one.
                    if !a.any { p.mark(Mark::Separator) } else if from > a.printed || a.gap { p.text.extend_from_slice(b"--\n") }
                    a.any = true;
                    while from < start {
                        let e = from + memchr(b'\n', &b[from..start]).unwrap() + 1;
                        self.line(a, b, name, from, e, b'-', p);
                        from = e;
                    }
                }
                self.line(a, b, name, start, end, b':', p);
                a.trail = self.after;
            }
        }
        a.selected < self.most
    }

    /// Searches the whole lines of `b[from..]`; false if nothing more is needed.
    fn scan(&self, re: &mut Re, a: &mut At, b: &[u8], from: usize, name: &[u8], p: &mut Piece) -> bool {
        re.new_text();
        let mut at = from;
        while at < b.len() {
            let m = re.find(b, at, b.len()).filter(|m| m.0 < b.len() || !b.ends_with(b"\n"));
            let (start, end) = match m {
                Some(m) => (memrchr(b'\n', &b[at..m.0]).map_or(at, |i| at + i + 1), memchr(b'\n', &b[m.1..]).map_or(b.len(), |i| m.1 + i + 1)),
                None => (b.len(), b.len()),
            };
            if self.invert {
                let region = at;
                while at < start {
                    // Lines next to each other are one group, even if one was left out as broken text.
                    if at > region { a.printed = a.printed.max(at); a.gap = false }
                    let e = memchr(b'\n', &b[at..start]).map_or(start, |i| at + i + 1);
                    if !self.select(re, a, b, name, at, e, None, p) { return false }
                    at = e;
                }
            } else if m.is_some() && !self.select(re, a, b, name, start, end, m, p) {
                return false;
            }
            at = end;
        }
        if self.context { self.trailing(a, b, name, b.len(), p) }
        true
    }

    /// Everything about one file whose text is known.
    fn text(&self, re: &mut Re, b: &mut [u8], name: &[u8], p: &mut Piece) {
        let mut a = At::default();
        let mut zero = if self.binary == Binary::Text { None } else { memchr(0, b) };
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
        if self.quiet { if a.selected > 0 { unsafe { libc::_exit(0) } } return }
        if self.count {
            if self.names { p.text.extend_from_slice(name); p.text.push(b':') }
            number(&mut p.text, a.selected, 0);
            p.text.push(b'\n');
        } else if self.list {
            if a.selected > 0 { p.text.extend_from_slice(name); p.text.push(b'\n') }
        } else if self.context && a.selected > 0 && (say || a.bad_text) {
            // GNU separates the next group from this one, although nothing was printed.
            p.mark(Mark::Used);
            if self.binary == Binary::Say { p.mark(Mark::Error([b"grep: ", name, b": binary file matches\n"].concat())) }
        } else if (say || a.bad_text) && self.binary == Binary::Say {
            p.mark(Mark::Error([b"grep: ", name, b": binary file matches\n"].concat()));
        }
    }

    fn fail(&self, name: &[u8], e: i32, p: &mut Piece) {
        self.failed.store(true, Relaxed);
        if !self.silent { p.mark(Mark::Error([b"grep: ", name, b": ", error_text(e).as_bytes(), b"\n"].concat())) }
    }

    /// One file by its name, printed as `name`.
    fn file(&self, l: &mut Local, path: &[u8], name: &[u8], p: &mut Piece) {
        let fd = match open(path) { Ok(fd) => fd, Err(e) => return self.fail(name, e, p) };
        self.opened(l, fd, name, p);
        unsafe { libc::close(fd) };
    }

    fn opened(&self, l: &mut Local, fd: i32, name: &[u8], p: &mut Piece) {
        let st = match stat_of(fd) { Ok(st) => st, Err(e) => return self.fail(name, e, p) };
        if self.output == Some((st.st_dev as u64, st.st_ino as u64)) && !self.quiet && !self.list && !self.count && self.most > 1 {
            self.failed.store(true, Relaxed);
            return p.mark(Mark::Error([b"grep: ", name, b": input file is also the output\n"].concat()));
        }
        let size = st.st_size as usize;
        if size > 16 << 20 {
            // A private view: changes to it stay here.
            let m = unsafe { libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_NORESERVE, fd, 0) };
            if m != libc::MAP_FAILED {
                unsafe { libc::madvise(m, size, libc::MADV_SEQUENTIAL) };
                self.text(&mut l.re, unsafe { std::slice::from_raw_parts_mut(m.cast(), size) }, name, p);
                unsafe { libc::munmap(m, size) };
                return;
            }
        }
        l.text.clear();
        l.text.reserve(size + 1);
        loop {
            let room = l.text.capacity() - l.text.len();
            if room == 0 { l.text.reserve(1 << 16); continue }
            let n = unsafe { libc::read(fd, l.text.as_mut_ptr().add(l.text.len()).cast(), room) };
            if n < 0 { if errno() == libc::EINTR { continue } return self.fail(name, errno(), p) }
            if n == 0 { break }
            unsafe { l.text.set_len(l.text.len() + n as usize) };
            // The size was right: that spares the read that says "end".
            if l.text.len() == size && size > 0 { break }
        }
        let mut b = std::mem::take(&mut l.text);
        self.text(&mut l.re, &mut b, name, p);
        l.text = b;
    }

    /// A pipe: search what is there, keep only what may still be needed.
    fn stream(&self, l: &mut Local, f: &In, out: &mut Out) {
        let name = b"(standard input)";
        let mut b: Vec<u8> = Vec::with_capacity(1 << 17);
        let (mut a, mut p) = (At::default(), Piece::default());
        let (mut from, mut say, mut binary) = (0, false, false);
        loop {
            let old = b.len();
            let n = f.read(&mut b, 1 << 16);
            if self.binary != Binary::Text && !binary && memchr(0, &b[old..]).is_some() {
                binary = true;
                if self.binary == Binary::Skip { a.selected = 0; break }
            }
            if binary { for c in &mut b[from..] { if *c == 0 { *c = b'\n' } } }
            let end = if n == 0 { b.len() } else { memrchr(b'\n', &b[old..]).map_or(0, |i| old + i + 1) };
            if end > from {
                if binary && !self.count && !self.quiet && !self.list {
                    if self.first(&mut l.re, &b[..end], from) { say = true; a.selected += 1; break }
                    from = end;
                } else {
                    let more = self.scan(&mut l.re, &mut a, &b[..end], from, name, &mut p);
                    from = end;
                    self.print(&mut p, out);
                    if !more { break }
                }
            }
            if n == 0 { break }
            // Lines that may be printed in front of a later match stay.
            let mut keep = from;
            for _ in 0..self.before {
                if keep <= a.printed { break }
                keep = memrchr(b'\n', &b[a.printed..keep - 1]).map_or(a.printed, |i| a.printed + i + 1);
            }
            if keep > 1 << 15 {
                if self.numbers && a.counted < keep { a.lines += memchr_iter(b'\n', &b[a.counted..keep]).count() as u64; a.counted = keep }
                b.drain(..keep);
                from -= keep;
                a.counted = a.counted.saturating_sub(keep);
                if a.printed < keep { a.gap = true }
                a.printed = a.printed.saturating_sub(keep);
            }
        }
        self.finish(&a, say, name, &mut p);
        self.print(&mut p, out);
    }

    fn print(&self, p: &mut Piece, out: &mut Out) {
        let mut at = 0;
        for (to, m) in p.marks.drain(..) {
            out.put(&p.text[at..to]);
            at = to;
            if let Mark::Error(e) = m { out.flush(); let _ = write_all(2, &e); }
        }
        out.put(&p.text[at..]);
        p.text.clear();
    }
}

impl Work for Job {
    type Local = Local;
    fn local(&self) -> Local {
        Local { re: self.re.clone(), text: Vec::new(), dir: Vec::new() }
    }
    fn run(&self, l: &mut Local, n: &Node, p: &mut Piece) {
        if !n.files.is_empty() {
            for f in &n.files {
                let path = walk::join(&n.path, f);
                self.file(l, &path, &path, p);
            }
            return;
        }
        let found = match walk::entries(&n.path, &mut l.dir) { Ok(f) => f, Err(e) => return self.fail(&n.path, e, p) };
        let mut files = Vec::new();
        for e in found {
            if e.kind == libc::DT_DIR {
                if self.exclude_dir.iter().any(|g| g.fits(&e.name)) { continue }
                if !files.is_empty() { p.mark(Mark::Node(Node::new(n.path.clone(), n.depth, std::mem::take(&mut files)))) }
                p.mark(Mark::Node(Node::new(walk::join(&n.path, &e.name), n.depth + 1, Vec::new())));
            } else if e.kind == libc::DT_REG {
                if !self.include.is_empty() && !self.include.iter().any(|g| g.fits(&e.name)) { continue }
                if self.exclude.iter().any(|g| g.fits(&e.name)) { continue }
                files.push(e.name);
                if files.len() == 16 { p.mark(Mark::Node(Node::new(n.path.clone(), n.depth, std::mem::take(&mut files)))) }
            }
        }
        if !files.is_empty() { p.mark(Mark::Node(Node::new(n.path.clone(), n.depth, files))) }
    }
}

pub fn grep(args: &[&'static [u8]]) -> Res {
    let utf8 = utf8_locale();
    let mut o = Opts { utf8, ..Opts::default() };
    let (mut fixed, mut word, mut whole_line, mut deep) = (false, false, false, false);
    let mut names: Option<bool> = None;
    let mut patterns: Option<Vec<&[u8]>> = None;
    let (mut before, mut after, mut both) = (None, None, None);
    let mut words = Vec::new();
    let (mut invert, mut count, mut list, mut quiet, mut only, mut numbers, mut silent) = (false, false, false, false, false, false, false);
    let mut most = u64::MAX;
    let mut binary = Binary::Say;
    let (mut include, mut exclude, mut exclude_dir) = (Vec::new(), Vec::new(), Vec::new());
    let mut i = 0;
    while i < args.len() {
        let a = args[i];
        i += 1;
        if a == b"--" { words.extend(&args[i..]); break }
        if let Some(long) = a.strip_prefix(b"--") {
            let eq = memchr(b'=', long);
            let (name, v) = (&long[..eq.unwrap_or(long.len())], eq.map(|e| &long[e + 1..]));
            match (name, v) {
                (b"include", Some(v)) if !v.is_empty() => include.push(Glob::new(v)),
                (b"exclude", Some(v)) if !v.is_empty() => exclude.push(Glob::new(v)),
                (b"exclude-dir", Some(v)) if !v.is_empty() && !v.ends_with(b"/") => exclude_dir.push(Glob::new(v)),
                (b"color" | b"colour", Some(b"never" | b"auto")) => {}
                (b"ignore-case", None) => o.icase = true,
                (b"extended-regexp", None) => o.extended = true,
                (b"fixed-strings", None) => fixed = true,
                (b"line-number", None) => numbers = true,
                (b"count", None) => count = true,
                (b"files-with-matches", None) => list = true,
                (b"quiet", None) => quiet = true,
                (b"invert-match", None) => invert = true,
                (b"word-regexp", None) => word = true,
                (b"only-matching", None) => only = true,
                (b"recursive", None) => deep = true,
                (b"no-messages", None) => silent = true,
                (b"no-filename", None) => names = Some(false),
                (b"with-filename", None) => names = Some(true),
                (b"text", None) => binary = Binary::Text,
                _ => return Err(Gnu),
            }
            continue;
        }
        if a.len() < 2 || a[0] != b'-' { words.push(a); continue }
        let mut k = 1;
        while k < a.len() {
            let c = a[k];
            k += 1;
            match c {
                b'n' => numbers = true,
                b'r' => deep = true,
                b'E' => o.extended = true,
                b'G' => o.extended = false,
                b'F' => fixed = true,
                b'i' | b'y' => o.icase = true,
                b'v' => invert = true,
                b'l' => list = true,
                b'o' => only = true,
                b'c' => count = true,
                b'h' => names = Some(false),
                b'H' => names = Some(true),
                b'I' => binary = Binary::Skip,
                b'a' => binary = Binary::Text,
                b'q' => quiet = true,
                b'w' => word = true,
                b'x' => whole_line = true,
                b's' => silent = true,
                b'0'..=b'9' if k == 2 && a[1..].iter().all(u8::is_ascii_digit) => { both = Some(parse(&a[1..])?); k = a.len() }
                b'e' | b'A' | b'B' | b'C' | b'm' => {
                    let v = if k < a.len() { &a[k..] } else { i += 1; args.get(i - 1).copied().ok_or(Gnu)? };
                    k = a.len();
                    match c {
                        b'e' => patterns.get_or_insert_default().push(v),
                        b'A' => after = Some(parse(v)?),
                        b'B' => before = Some(parse(v)?),
                        b'C' => both = Some(parse(v)?),
                        _ => most = parse(v)?,
                    }
                }
                _ => return Err(Gnu),
            }
        }
    }
    let patterns = match patterns { Some(p) => p, None => { if words.is_empty() { return Err(Gnu) } vec![words.remove(0)] } };
    let patterns: Vec<&[u8]> = patterns.into_iter().flat_map(|p| p.split(|b| *b == b'\n')).collect();
    let context = before.is_some() || after.is_some() || both.is_some();
    let (before, after) = (before.or(both).unwrap_or(0) as usize, after.or(both).unwrap_or(0) as usize);
    // Rare together, and not obvious.
    if most == 0 || (fixed && o.extended) || (list as u8 + count as u8 + quiet as u8 > 1) || (only && (context || invert || word)) || (context && most != u64::MAX) || (word && whole_line) { return Err(Gnu) }
    if !include.is_empty() && !exclude.is_empty() { return Err(Gnu) }
    let named = !include.is_empty() || !exclude.is_empty();
    if !deep && (named || !exclude_dir.is_empty()) { return Err(Gnu) }
    walk::set_locale();
    let re = Re::new(&patterns, fixed, if word { Whole::Word } else if whole_line { Whole::Line } else { Whole::No }, only && !count && !list && !quiet, o)?;
    let output = stat_of(1).ok().filter(|s| is(s, libc::S_IFREG)).map(|s| (s.st_dev as u64, s.st_ino as u64));
    let mut job = Job {
        re, invert, count, list, quiet, only, numbers, names: false, silent, context, before, after, most, binary, utf8, include, exclude, exclude_dir, output,
        found: AtomicBool::new(false), failed: AtomicBool::new(false),
    };
    let mut out = Out::new("grep", 2);
    if deep {
        let mut start = Vec::new();
        if words.is_empty() { start.push(Node::new(Vec::new(), 0, Vec::new())) }
        for w in &words {
            let c = std::ffi::CString::new(*w).unwrap();
            let mut st = unsafe { std::mem::zeroed::<libc::stat>() };
            if *w == b"-" || w.is_empty() || unsafe { libc::stat(c.as_ptr(), &mut st) } < 0 { return Err(Gnu) }
            if is(&st, libc::S_IFDIR) {
                let bare = w.strip_suffix(b"/").unwrap_or(w);
                let last = &bare[memrchr(b'/', bare).map_or(0, |i| i + 1)..];
                if w.ends_with(b"//") || job.exclude_dir.iter().any(|g| g.fits(last) || g.fits(w)) { return Err(Gnu) }
                start.push(Node::new(w.to_vec(), 0, Vec::new()));
            } else {
                if !is(&st, libc::S_IFREG) || named || words.len() == 1 { return Err(Gnu) }
                start.push(Node::new(Vec::new(), 0, vec![w.to_vec()]));
            }
        }
        job.names = names.unwrap_or(true);
        walk::run(&job, start, &mut out);
    } else {
        let files = open_all(&words)?;
        job.names = names.unwrap_or(words.len() > 1);
        let mut l = job.local();
        l.re = job.re.clone();
        let mut printed = false;
        for f in &files {
            if f.fd == 0 {
                // From a file GNU may leave off in the middle, and the next command goes on there.
                if f.regular && (most != u64::MAX || quiet || list || f.seek(0, libc::SEEK_CUR) != 0) { return if out.untouched() && out.buf.is_empty() { Err(Gnu) } else { Ok(2) } }
                if files.len() > 1 { return Err(Gnu) }
                if !f.regular { job.stream(&mut l, f, &mut out); break }
            }
            let mut p = Piece::default();
            job.opened(&mut l, f.fd, if f.fd == 0 { b"(standard input)" } else { f.name }, &mut p);
            let mut at = 0;
            for (to, m) in p.marks {
                if to > at { out.put(&p.text[at..to]); printed = true }
                at = to;
                match m {
                    Mark::Error(e) => { out.flush(); let _ = write_all(2, &e); }
                    Mark::Separator => if printed { out.put(b"--\n") },
                    Mark::Used => printed = true,
                    Mark::Node(_) => {}
                }
            }
            if p.text.len() > at { out.put(&p.text[at..]); printed = true }
            if f.fd > 2 { unsafe { libc::close(f.fd) }; }
        }
    }
    out.flush();
    Ok(if job.failed.load(Relaxed) { 2 } else if job.found.load(Relaxed) { 0 } else { 1 })
}
