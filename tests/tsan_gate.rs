//! ThreadSanitizer exercises the production mutex and its Linux futex handoff.

#[path = "../src/futex.rs"]
mod linux_futex;
#[allow(dead_code)]
#[path = "../src/lock.rs"]
mod lock;

use std::{
    hint::black_box,
    sync::{
        Barrier,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};

mod os {
    unsafe extern "C" {
        pub fn syscall(number: core::ffi::c_long, ...) -> core::ffi::c_long;
        fn __errno_location() -> *mut core::ffi::c_int;
    }

    pub fn errno() -> i32 {
        // SAFETY: libc returns this thread's live, aligned errno cell.
        unsafe { *__errno_location() }
    }

    pub fn set_errno(value: i32) {
        // SAFETY: this thread exclusively owns its live errno cell.
        unsafe { *__errno_location() = value };
    }
}

mod futex {
    use super::{AtomicU32, Ordering, linux_futex};

    pub static WAITS: AtomicU32 = AtomicU32::new(0);

    pub fn wait(gate: &AtomicU32, expected: u32) {
        // Observe the contended path without adding a happens-before edge.
        WAITS.fetch_add(1, Ordering::Relaxed);
        linux_futex::wait(gate, expected);
    }

    pub fn wake(gate: &AtomicU32, count: u32) {
        linux_futex::wake(gate, count);
    }
}

fn handoff() {
    const WORKERS: u32 = 4;
    const UPDATES: u32 = 512;
    let payload = lock::Mutex::new(0u32);

    thread::scope(|scope| {
        let mut first_owner = payload.lock();
        for _ in 0..WORKERS {
            scope.spawn(|| {
                for _ in 0..UPDATES {
                    *payload.lock() += 1;
                }
            });
        }
        while futex::WAITS.load(Ordering::Relaxed) == 0 {
            thread::yield_now();
        }
        *first_owner = 1;
        drop(first_owner);
    });
    assert_eq!(*payload.lock(), 1 + WORKERS * UPDATES);
    println!("contended allocator futex handoff completed");
}

#[inline(never)]
fn race_write(word: &AtomicU32, value: u32) {
    // This negative control deliberately races two non-atomic writes to live
    // fixture storage. ThreadSanitizer must reject the access.
    unsafe { black_box(word.as_ptr()).write_volatile(value) };
}

fn race_canary() {
    let word = AtomicU32::new(0);
    // Both writes happen after the start barrier and before the finish
    // barrier. Distinct barriers keep arrival at the finish from ordering
    // either write with a thread still leaving the start.
    let start = Barrier::new(2);
    let finish = Barrier::new(2);
    thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            race_write(&word, 1);
            finish.wait();
        });
        start.wait();
        race_write(&word, 2);
        finish.wait();
    });
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        None => handoff(),
        Some("race") => race_canary(),
        Some(mode) => panic!("unknown ThreadSanitizer mode: {mode}"),
    }
}
