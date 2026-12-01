#![allow(
    dead_code,
    reason = "This focused host regression imports the complete policy module."
)]
#[path = "../src/runtime.rs"]
mod runtime;
mod os {
    use std::sync::atomic::{AtomicU64, Ordering};
    pub const EALREADY: i32 = 114;
    pub const EINVAL: i32 = 22;
    pub static TIME: AtomicU64 = AtomicU64::new(1000);
    pub static CLOCK_CALLS: AtomicU64 = AtomicU64::new(0);
    pub fn monotonic_seconds() -> u64 {
        CLOCK_CALLS.fetch_add(1, Ordering::Relaxed);
        TIME.load(Ordering::Relaxed)
    }
}
fn main() {
    use std::sync::atomic::Ordering;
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
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(1519, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 1);
    runtime::allocated(100 << 30);
    assert_eq!(runtime::status().restart_recommended, 1);
}
