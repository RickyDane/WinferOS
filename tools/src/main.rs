//! The text tools agents and Debian's own scripts call most, as one small static program that does what GNU's do.
//! The name it is called by says which tool it is.
#![no_main]

mod alloc;
mod find;
mod grep;
mod help;
mod ls;
mod opts;
mod re;
mod runs;
mod sed;
mod small;
mod sort;
mod tables;
mod tail;
mod util;
mod walk;

use std::ffi::CStr;
use util::Args;

#[global_allocator]
static MEMORY: alloc::Fast = alloc::Fast;

/// Without Rust's own start-up: it costs system calls and would ignore SIGPIPE, which these tools have to die of.
#[unsafe(no_mangle)]
pub extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    let mut args: Args = (0..argc as usize).map(|i| unsafe { CStr::from_ptr::<'static>(*argv.add(i)) }.to_bytes()).collect();
    if args.is_empty() { return 127 }
    // Also as `agent-tools grep ...`.
    if util::base(args[0]) == b"agent-tools" && args.len() > 1 { args.remove(0); }
    util::set_prog(args[0]);
    let rest = &args[1..];
    let code = match util::base(args[0]) {
        b"cat" => small::cat(rest),
        b"cut" => small::cut(rest),
        b"find" => find::find(rest),
        b"grep" => grep::grep(rest, None),
        b"egrep" => grep::grep(rest, Some(b'E')),
        b"fgrep" => grep::grep(rest, Some(b'F')),
        b"head" => small::head(rest),
        b"ls" => ls::ls(rest, 0),
        b"dir" => ls::ls(rest, 1),
        b"vdir" => ls::ls(rest, 2),
        b"nl" => small::nl(rest),
        b"sed" => sed::sed(rest),
        b"sort" => sort::sort(rest),
        b"tail" => tail::tail(rest),
        b"uniq" => small::uniq(rest),
        b"wc" => small::wc(rest),
        _ => { util::say(b"agent-tools: cat cut find grep head ls nl sed sort tail uniq wc\n"); 127 }
    };
    util::exit(code)
}
