//! Sequentially consistent admission and drain for moving reallocations.
#![forbid(unsafe_code)]
use crate::{futex, os};
use core::sync::atomic::{AtomicU32, Ordering};

#[inline]
pub fn try_enter(fork: &AtomicU32, active: &AtomicU32) -> bool {
    if fork.load(Ordering::SeqCst) != 0 {
        return false;
    }
    if active
        .try_update(Ordering::SeqCst, Ordering::Relaxed, |n| {
            (n < i32::MAX.cast_unsigned()).then(|| n + 1)
        })
        .is_err()
    {
        os::fatal("too many concurrent resizes");
    }
    // With SC ordering, either this check precedes fork closing admission
    // and fork sees our counter, or we withdraw without marking an object busy.
    if fork.load(Ordering::SeqCst) == 0 {
        true
    } else {
        leave(fork, active);
        false
    }
}

#[inline]
pub fn leave(fork: &AtomicU32, active: &AtomicU32) {
    if active.fetch_sub(1, Ordering::SeqCst) == 1 && fork.load(Ordering::SeqCst) != 0 {
        futex::wake(active, i32::MAX.cast_unsigned());
    }
}

pub fn wait_open(fork: &AtomicU32) {
    while fork.load(Ordering::SeqCst) != 0 {
        futex::wait(fork, 1);
    }
}

pub fn close_and_drain<'a>(fork: &AtomicU32, active: impl Iterator<Item = &'a AtomicU32>) {
    fork.store(1, Ordering::SeqCst);
    for gate in active {
        loop {
            let count = gate.load(Ordering::SeqCst);
            if count == 0 {
                break;
            }
            futex::wait(gate, count);
        }
    }
}

pub fn reopen(fork: &AtomicU32) {
    fork.store(0, Ordering::SeqCst);
    futex::wake(fork, i32::MAX.cast_unsigned());
}
