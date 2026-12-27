//! Options as GNU's getopt_long reads them: anywhere between the operands, joined, shortened, with its messages.
use crate::util::*;

/// How a long option is spelled, whether it takes a value (0 no, 1 yes, 2 maybe) and what it is reported as.
pub type Long = (&'static str, u8, i32);

pub struct Found {
    pub opts: List,
    pub rest: Vec<&'static [u8]>,
}

type Opt = (i32, Option<&'static [u8]>);

/// The options one after the other. What ends the program (a wrong option, `--help`) does so when its turn comes.
pub struct List { all: std::vec::IntoIter<Opt>, end: Option<Box<dyn FnOnce()>> }

impl Iterator for List {
    type Item = Opt;
    fn next(&mut self) -> Option<Opt> {
        let o = self.all.next();
        if o.is_none() && let Some(e) = self.end.take() { e() }
        o
    }
}

/// Codes of long options without a short form start here.
pub const L: i32 = 256;
const HELP: i32 = -2;
const VERSION: i32 = -3;

/// Says what is wrong with the call and ends.
pub fn usage(code: i32) -> ! {
    let p = prog();
    let name = String::from_utf8_lossy(p);
    if base(p) == b"grep" { say(b"Usage: grep [OPTION]... PATTERNS [FILE]...\n") }
    say(format!("Try '{name} --help' for more information.\n").as_bytes());
    exit(code)
}

pub fn bad(code: i32, what: impl AsRef<[u8]>) -> ! {
    say(&[prog(), b": ", what.as_ref(), b"\n"].concat());
    usage(code)
}

/// `short` is getopt's: a letter, with `:` behind it if it takes a value, `::` if it may. If it starts with `-`,
/// operands in front of `--` are options with code 1; with `-+` a `-2` behind a `+1` has code 2.
pub fn read(args: &[&'static [u8]], short: &str, long: &[Long], code: i32) -> Found {
    let mut opts = Vec::new();
    let mut rest = Vec::new();
    let end = collect(args, short, long, &mut opts, &mut rest).err().map(|e| -> Box<dyn FnOnce()> { Box::new(move || match e {
        End::Help => crate::help::help(),
        End::Version => crate::help::version(),
        End::Bad(what) => bad(code, what),
    }) });
    Found { opts: List { all: opts.into_iter(), end }, rest }
}

enum End { Help, Version, Bad(Vec<u8>) }

fn collect(args: &[&'static [u8]], short: &str, long: &[Long], opts: &mut Vec<Opt>, rest: &mut Vec<&'static [u8]>) -> Result<(), End> {
    let bad = |what: String| End::Bad(what.into_bytes());
    let strict = var("POSIXLY_CORRECT").is_some();
    let mut i = 0;
    while i < args.len() {
        let a = args[i];
        i += 1;
        if a == b"--" { rest.extend(&args[i..]); break }
        if a.len() < 2 || a[0] != b'-' {
            if strict { rest.push(a); rest.extend(&args[i..]); break }
            if !short.starts_with('-') { rest.push(a); continue }
            opts.push((1, Some(a)));
            if short.starts_with("-+") && a.starts_with(b"+") && let Some(&[b'-', b'0'..=b'9', ..]) = args.get(i) { opts.push((2, Some(args[i]))); i += 1 }
            continue;
        }
        if let Some(l) = a.strip_prefix(b"--") {
            let eq = l.iter().position(|b| *b == b'=');
            let (name, v) = (&l[..eq.unwrap_or(l.len())], eq.map(|e| &l[e + 1..]));
            let all = || long.iter().copied().chain([("help", 0, HELP), ("version", 0, VERSION)]);
            let hits: Vec<Long> = all().filter(|(n, ..)| n.as_bytes() == name).collect();
            let hits = if hits.is_empty() { all().filter(|(n, ..)| n.as_bytes().starts_with(name)).collect() } else { hits };
            let Some(&(full, takes, c)) = hits.first() else { return Err(End::Bad([b"unrecognized option '", a, b"'"].concat())) };
            if hits.iter().any(|h| h.2 != c || h.1 != takes) {
                return Err(bad(format!("option '{}' is ambiguous; possibilities:{}", String::from_utf8_lossy(a), hits.iter().map(|h| format!(" '--{}'", h.0)).collect::<String>())))
            }
            let v = match (takes, v) {
                (0, Some(_)) => return Err(bad(format!("option '--{full}' doesn't allow an argument"))),
                (1, None) => { i += 1; Some(*args.get(i - 1).ok_or_else(|| bad(format!("option '--{full}' requires an argument")))?) }
                (_, v) => v,
            };
            match c { HELP => return Err(End::Help), VERSION => return Err(End::Version), _ => opts.push((c, v)) }
            continue;
        }
        let mut k = 1;
        while k < a.len() {
            let c = a[k];
            k += 1;
            let at = short.bytes().position(|s| s == c && !matches!(c, b':' | b'-' | b'+')).ok_or_else(|| End::Bad([b"invalid option -- '", &[c][..], b"'"].concat()))?;
            let takes = short.as_bytes()[at + 1..].iter().take_while(|b| **b == b':').count();
            // A digit right behind another one has an empty value, as it belongs to the same number.
            let v = if takes == 0 { (k > 2 && c.is_ascii_digit() && a[k - 2].is_ascii_digit()).then_some(&b""[..]) } else {
                let own = &a[k..];
                k = a.len();
                if !own.is_empty() { Some(own) } else if takes == 2 { None } else {
                    i += 1;
                    Some(*args.get(i - 1).ok_or_else(|| End::Bad([b"option requires an argument -- '", &[c][..], b"'"].concat()))?)
                }
            };
            opts.push((c as i32, v));
        }
    }
    Ok(())
}

/// One of a few words, which may be shortened.
pub fn word<T: Copy>(option: &str, v: &'static [u8], words: &[(&str, T)], code: i32) -> T {
    if let Some(w) = words.iter().find(|w| w.0.as_bytes() == v) { return w.1 }
    let hits: Vec<_> = words.iter().filter(|w| w.0.as_bytes().starts_with(v)).collect();
    if hits.len() == 1 && !v.is_empty() { return hits[0].1 }
    let why = if hits.is_empty() { "invalid" } else { "ambiguous" };
    say(&[prog(), format!(": {why} argument ").as_bytes(), &quote(v), b" for ", &quote(option.as_bytes()), b"\nValid arguments are:\n"].concat());
    for w in words { say(&[b"  - ", &quote(w.0.as_bytes())[..], b"\n"].concat()) }
    usage(code)
}

/// A count with a unit: `5`, `2K`, `1MB`; what is too large is the largest. None if it isn't one.
pub fn size(v: &[u8]) -> Option<u64> {
    let v = &v[v.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(v.len())..];
    let v = v.strip_prefix(b"+").filter(|r| r.first().is_some_and(u8::is_ascii_digit)).unwrap_or(v);
    let n = v.iter().position(|b| !b.is_ascii_digit()).unwrap_or(v.len());
    let (digits, unit) = v.split_at(n);
    let one = |unit: &[u8]| -> Option<u64> {
        let power = |c: u8| b"KMGTPEZYRQ".iter().position(|u| *u == if matches!(c, b'k' | b'm') { c - 32 } else { c }).map(|p| p as u32 + 1);
        Some(match unit {
            b"" => 1,
            b"b" => 512,
            [c] => 1024u64.saturating_pow(power(*c)?),
            [c, b'B'] => 1000u64.saturating_pow(power(*c)?),
            [c, b'i', b'B'] => 1024u64.saturating_pow(power(*c)?),
            _ => return None,
        })
    };
    if digits.is_empty() && unit.is_empty() { return None }
    let n = digits.iter().fold(if digits.is_empty() { 1 } else { 0u64 }, |n, d| n.saturating_mul(10).saturating_add((d - b'0') as u64));
    Some(n.saturating_mul(one(unit)?))
}
