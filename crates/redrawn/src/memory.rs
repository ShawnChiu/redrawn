//! Counts what the tests hold in memory.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// The allocator that there is anyway, and how much each thread has got from it and not given back.
struct Counting;

thread_local!(static HELD: Cell<isize> = const { Cell::new(0) });

/// In bytes, of this thread.
pub fn held() -> isize {
    HELD.get()
}

fn count(bytes: isize) {
    // There is none any more while a thread ends.
    let _ = HELD.try_with(|held| held.set(held.get() + bytes));
}

// SAFETY: all is done by `System`.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;
