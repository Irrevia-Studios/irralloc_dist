//! Atomic ownership and handoff for the nonallocating futex mutex.
#![forbid(unsafe_code)]
use crate::futex;
use core::sync::atomic::{AtomicU32, Ordering};

#[inline]
pub fn acquire(gate: &AtomicU32) {
    if gate
        .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        acquire_contended(gate);
    }
}

#[cold]
#[inline(never)]
fn acquire_contended(gate: &AtomicU32) {
    if spin(gate) {
        return;
    }
    while gate.swap(2, Ordering::Acquire) != 0 {
        futex::wait(gate, 2);
    }
}

fn spin(gate: &AtomicU32) -> bool {
    // Short holders may finish before a futex round trip. Existing waiters
    // retain the contended state and go straight to the wake/wait protocol.
    for _ in 0..40 {
        match gate.load(Ordering::Relaxed) {
            0 => {
                if gate
                    .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
                    .is_ok()
                {
                    return true;
                }
            }
            1 => core::hint::spin_loop(),
            _ => return false,
        }
    }
    false
}

#[inline]
pub fn release(gate: &AtomicU32) {
    if gate.swap(0, Ordering::Release) == 2 {
        futex::wake(gate, 1);
    }
}
