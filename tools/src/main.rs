//! The text tools agents call most, as one small static program. What a tool here doesn't know, it leaves to the
//! GNU original in /usr/bin: options, odd patterns, other locales and every error message. That is decided before the
//! first byte is written, so the output is always GNU's.
#![no_main]

mod alloc;
mod find;
mod grep;
mod ls;
mod re;
mod sed;
mod small;
mod sort;
mod tables;
mod util;
mod walk;

#[global_allocator]
static MEMORY: alloc::Fast = alloc::Fast;

use std::ffi::{CStr, CString};
use util::{Args, Gnu};

/// Without Rust's own start-up: it costs system calls and would ignore SIGPIPE, which these tools have to die of.
#[unsafe(no_mangle)]
pub extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    let args: Args = (0..argc as usize).map(|i| unsafe { CStr::from_ptr::<'static>(*argv.add(i)) }.to_bytes()).collect();
    let Some(first) = args.first() else { return 127 };
    let name = &first[first.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1)..];
    let rest = &args[1..];
    let done = if util::foreign_settings() {
        Err(Gnu)
    } else {
        match name {
            b"cat" => small::cat(rest),
            b"head" => small::head(rest),
            b"tail" => small::tail(rest),
            b"wc" => small::wc(rest),
            b"cut" => small::cut(rest),
            b"nl" => small::nl(rest),
            b"uniq" => small::uniq(rest),
            b"sort" => sort::sort(rest),
            b"grep" => grep::grep(rest),
            b"sed" => sed::sed(rest),
            b"ls" => ls::ls(rest),
            b"find" => find::find(rest),
            _ => return 127,
        }
    };
    let code = match done {
        Ok(code) => code,
        // For tests: shows what is left to GNU.
        Err(Gnu) if cfg!(feature = "strict") => 99,
        Err(Gnu) => {
            let path = CString::new([b"/usr/bin/", name].concat()).unwrap();
            unsafe { libc::execv(path.as_ptr(), argv) };
            127
        }
    };
    unsafe { libc::_exit(code) }
}
