//! Verify bootstrap recovery and resize admission in modeled fork callbacks.
#![allow(dead_code, reason = "This harness selects bootstrap and resize gates.")]

#[path = "../../src/bootstrap.rs"]
mod bootstrap;
#[path = "../../src/lock.rs"]
mod lock;
#[path = "../../src/references.rs"]
mod references;

mod config {
    pub const WARNINGS_ARE_ERRORS: bool = true;
}

mod geometry {
    pub const ARENAS: usize = 2;
}

mod os {
    use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

    pub static PID: AtomicU32 = AtomicU32::new(0);

    pub fn process_id() -> u32 {
        PID.load(Relaxed)
    }

    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }

    pub fn diagnostic(_: &[u8]) {
        unreachable!("the harness does not underflow references");
    }
}

mod futex {
    use crate::references::ResizeScope;
    use core::{
        ptr,
        sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed},
    };

    static HELD: AtomicPtr<ResizeScope> = AtomicPtr::new(ptr::null_mut());
    pub static WAKES: AtomicU32 = AtomicU32::new(0);

    pub fn hold_until_wait(scope: ResizeScope) {
        assert!(HELD.swap(Box::into_raw(Box::new(scope)), Relaxed).is_null());
    }

    pub fn wait(gate: &AtomicU32, expected: u32) {
        let held = HELD.swap(ptr::null_mut(), Relaxed);
        assert!(
            !held.is_null(),
            "only a single modeled mover can block fork"
        );
        assert_eq!(expected, 1);
        assert_eq!(gate.load(Relaxed), 1);
        // SAFETY: the swap transfers this unique, live Box to the waiter.
        drop(unsafe { Box::from_raw(held) });
        assert_eq!(gate.load(Relaxed), 0);
    }

    pub fn wake(_: &AtomicU32, count: u32) {
        assert_eq!(count, i32::MAX.cast_unsigned());
        WAKES.fetch_add(1, Relaxed);
    }
}

use core::sync::atomic::Ordering::Relaxed;
use references::ResizeScope;

#[kani::proof]
#[kani::unwind(4)]
fn bootstrap_recovery_resets_an_inherited_gate_once() {
    let parent = u32::from(kani::any::<u16>()) + 1;
    let child = parent | (1 << 20);
    let init = bootstrap::InitLock::new();
    os::PID.store(parent, Relaxed);

    // The modeled child inherits a held gate without the parent's live guard.
    core::mem::forget(init.lock(|| panic!("first initialization cannot recover")));
    os::PID.store(child, Relaxed);
    let mut recovered = false;
    drop(init.lock(|| recovered = true));
    assert!(recovered);
    drop(init.lock(|| panic!("the child recovers only once")));
}

#[kani::proof]
#[kani::unwind(4)]
fn prepare_drains_an_admitted_resize_and_closes_every_shard() {
    let arena = usize::from(kani::any::<bool>());
    let child: bool = kani::any();
    let resize = ResizeScope::try_enter(arena).unwrap();
    futex::hold_until_wait(resize);

    references::before_fork();
    assert_eq!(futex::WAKES.load(Relaxed), 1);
    assert!(ResizeScope::try_enter(0).is_none());
    assert!(ResizeScope::try_enter(1).is_none());
    if child {
        references::child_fork();
    } else {
        references::after_fork();
    }
    references::wait_for_admission();
    assert!(ResizeScope::try_enter(0).is_some());
    assert!(ResizeScope::try_enter(1).is_some());
    assert_eq!(futex::WAKES.load(Relaxed), if child { 1 } else { 2 });
}
