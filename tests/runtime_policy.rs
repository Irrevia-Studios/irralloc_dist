#![allow(
    dead_code,
    reason = "This focused host regression imports the complete policy module."
)]
#[path = "../src/futex.rs"]
mod futex;
#[path = "../src/lock.rs"]
mod lock;
#[path = "../src/runtime.rs"]
mod runtime;
mod os {
    use std::sync::atomic::{AtomicU64, Ordering};
    pub const EALREADY: i32 = 114;
    pub const EINVAL: i32 = 22;
    pub static TIME: AtomicU64 = AtomicU64::new(1000);
    pub static CLOCK_CALLS: AtomicU64 = AtomicU64::new(0);

    unsafe extern "C" {
        pub fn syscall(number: core::ffi::c_long, ...) -> core::ffi::c_long;
        fn __errno_location() -> *mut i32;
    }

    pub fn errno() -> i32 {
        // SAFETY: libc returns this thread's live, aligned errno cell.
        unsafe { *__errno_location() }
    }

    pub fn set_errno(value: i32) {
        // SAFETY: This thread owns its writable errno cell for the call.
        unsafe { *__errno_location() = value };
    }

    pub fn monotonic_seconds() -> u64 {
        CLOCK_CALLS.fetch_add(1, Ordering::Relaxed);
        TIME.load(Ordering::Relaxed)
    }
}
fn activation_at_zero() {
    use std::sync::atomic::Ordering::Relaxed;
    os::TIME.store(0, Relaxed);
    assert_eq!(runtime::activate_privileged(false), Ok(()));
    runtime::allocated(16 << 40);
    runtime::retired(16 << 40);

    os::TIME.store(299, Relaxed);
    assert_eq!(runtime::activate_privileged(true), Err(os::EALREADY));
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(300, Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(359, Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(360, Relaxed);
    assert_eq!(runtime::status().restart_recommended, 1);
}

fn main() {
    use std::sync::atomic::Ordering;
    if std::env::args().nth(1).as_deref() == Some("zero-origin") {
        return activation_at_zero();
    }
    assert!(!runtime::privileged());
    assert_eq!(runtime::status().enabled, 0);
    assert_eq!(os::CLOCK_CALLS.load(Ordering::Relaxed), 0);
    assert!(runtime::activate_privileged(false).is_ok());
    assert!(runtime::force_guard());
    assert_eq!(runtime::activate_privileged(true), Err(os::EALREADY));
    runtime::allocated(4 << 30);
    runtime::retired(3 << 30);
    os::TIME.store(1400, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);
    runtime::note_slab_pressure(24 << 30, 32 << 30);
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(1459, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);
    runtime::allocated(40 << 30);
    assert_eq!(runtime::status().restart_recommended, 0);
    runtime::retired(40 << 30);
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(1518, Ordering::Relaxed);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..1024 {
                    assert_eq!(runtime::status().restart_recommended, 0);
                }
            });
        }
    });
    os::TIME.store(1519, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 1);
    runtime::allocated(100 << 30);
    assert_eq!(runtime::status().restart_recommended, 1);
}
