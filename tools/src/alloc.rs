//! Memory for programs that live for milliseconds on many cores: every thread cuts pieces off its own block and keeps
//! what is freed in lists by size. musl's own allocator has one lock for all.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ptr::null_mut;

pub struct Fast;

struct Mine {
    at: usize,
    end: usize,
    free: [*mut u8; CLASSES],
}

/// 16 bytes to 32 KB in powers of two.
const CLASSES: usize = 12;
const LARGEST: usize = 16 << (CLASSES - 1);
const BLOCK: usize = 1 << 20;

thread_local! {
    static MINE: UnsafeCell<Mine> = const { UnsafeCell::new(Mine { at: 0, end: 0, free: [null_mut(); CLASSES] }) };
}

fn class(size: usize) -> usize {
    (size.max(16).next_power_of_two().trailing_zeros() - 4) as usize
}

/// Without this, Rust ends the program with a signal.
fn there(p: *mut u8) -> *mut u8 {
    if p.is_null() { crate::util::die(2, "memory exhausted") }
    p
}

unsafe impl GlobalAlloc for Fast {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.size() > LARGEST || l.align() > 16 { return there(unsafe { System.alloc(l) }) }
        MINE.with(|m| unsafe {
            let m = &mut *m.get();
            let c = class(l.size());
            let first = m.free[c];
            if !first.is_null() {
                m.free[c] = *(first as *mut *mut u8);
                return first;
            }
            let size = 16 << c;
            if m.end - m.at < size {
                let b = libc::mmap(null_mut(), BLOCK, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0);
                if b == libc::MAP_FAILED { return null_mut() }
                m.at = b as usize;
                m.end = m.at + BLOCK;
            }
            m.at += size;
            (m.at - size) as *mut u8
        })
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if l.size() > LARGEST || l.align() > 16 { return unsafe { System.dealloc(p, l) } }
        MINE.with(|m| unsafe {
            let m = &mut *m.get();
            let c = class(l.size());
            *(p as *mut *mut u8) = m.free[c];
            m.free[c] = p;
        })
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        unsafe {
            if l.size() > LARGEST && size > LARGEST && l.align() <= 16 { return there(System.realloc(p, l, size)) }
            if size <= LARGEST && l.size() <= LARGEST && l.align() <= 16 && class(size) == class(l.size()) { return p }
            let new = self.alloc(Layout::from_size_align_unchecked(size, l.align()));
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(p, new, l.size().min(size));
                self.dealloc(p, l);
            }
            new
        }
    }
}
