//! Fixed-width Linux x86-64 futex boundary; callers supply live aligned atomics.
use crate::os;
use core::{ffi::c_long, sync::atomic::AtomicU32};

const SYS_FUTEX: c_long = 202;
const FUTEX_WAIT_PRIVATE: c_long = 128;
const FUTEX_WAKE_PRIVATE: c_long = 129;

pub fn wait(gate: &AtomicU32, expected: u32) {
    let saved_errno = os::errno();
    // SAFETY: gate is a live, aligned four-byte atomic throughout the syscall.
    // FUTEX_WAIT_PRIVATE only reads it. All six variadic operands have the
    // native syscall word width; NULL means an unbounded, nonallocating wait.
    unsafe {
        os::syscall(
            SYS_FUTEX,
            core::ptr::from_ref(gate),
            FUTEX_WAIT_PRIVATE,
            c_long::from(expected),
            0usize,
            0usize,
            0usize,
        );
    }
    os::set_errno(saved_errno);
}

pub fn wake(gate: &AtomicU32, count: u32) {
    let saved_errno = os::errno();
    // SAFETY: FUTEX_WAKE_PRIVATE does not dereference user payloads or modify
    // the atomic. The borrowed gate is live/aligned; all operands are words.
    unsafe {
        os::syscall(
            SYS_FUTEX,
            core::ptr::from_ref(gate),
            FUTEX_WAKE_PRIVATE,
            c_long::from(count),
            0usize,
            0usize,
            0usize,
        );
    }
    os::set_errno(saved_errno);
}
