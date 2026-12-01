//! Model the production futex gate with an instrumented atomic and payload.

#[cfg(test)]
extern crate self as core;
#[cfg(test)]
use std::{marker, ops};
#[cfg(test)]
mod sync {
    pub mod atomic {
        pub use loom::sync::atomic::{AtomicU32, Ordering};
    }
}
#[cfg(test)]
mod hint {
    pub use std::hint::spin_loop;
}
#[cfg(test)]
#[path = "../../../src/lock_gate.rs"]
mod gate;

#[cfg(test)]
mod futex {
    use loom::sync::{
        Condvar, Mutex,
        atomic::{AtomicU32, Ordering},
    };

    // The test uses one futex word. The parking lock serializes comparison and
    // waiter registration with wakeup, as the kernel does for a futex address.
    loom::lazy_static! {
        static ref PARK: Mutex<()> = Mutex::new(());
        static ref WAKE: Condvar = Condvar::new();
    }

    pub fn wait(gate: &AtomicU32, expected: u32) {
        let guard = PARK.lock().unwrap();
        if gate.load(Ordering::Relaxed) == expected {
            drop(WAKE.wait(guard).unwrap());
        }
    }

    pub fn wake(_: &AtomicU32, count: u32) {
        assert_eq!(count, 1);
        let _guard = PARK.lock().unwrap();
        WAKE.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::gate;
    use loom::{
        cell::UnsafeCell,
        sync::{Arc, atomic::AtomicU32},
        thread,
    };

    #[test]
    fn contended_handoff_preserves_exclusive_payload_access() {
        let mut model = loom::model::Builder::new();
        model.preemption_bound = Some(2);
        model.check(|| {
            let word = Arc::new(AtomicU32::new(0));
            let payload = Arc::new(UnsafeCell::new(0u32));
            gate::acquire(&word);
            let waiters = [(); 2].map(|()| {
                let word = Arc::clone(&word);
                let payload = Arc::clone(&payload);
                thread::spawn(move || {
                    gate::acquire(&word);
                    // SAFETY: the production gate is required to exclude every
                    // other payload access. Loom tracks this entire raw access.
                    payload.with_mut(|p| unsafe { *p += 1 });
                    gate::release(&word);
                })
            });
            // SAFETY: this thread acquired the same gate before spawning the
            // waiters. The payload is initialized and retained by its Arc.
            payload.with_mut(|p| unsafe { *p = 1 });
            gate::release(&word);
            for waiter in waiters {
                waiter.join().unwrap();
            }
            // SAFETY: both threads joined and retain no pointer to the payload.
            assert_eq!(payload.with(|p| unsafe { *p }), 3);
        });
    }
}
