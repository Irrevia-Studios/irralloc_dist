#[path = "../src/futex.rs"]
mod futex;
#[allow(dead_code)]
#[path = "../src/lock.rs"]
mod lock;
mod os {
    unsafe extern "C" {
        #[link_name = "fixture_syscall"]
        pub fn syscall(number: core::ffi::c_long, ...) -> core::ffi::c_long;
        fn __errno_location() -> *mut core::ffi::c_int;
        pub fn fixture_waits() -> u32;
        pub fn fixture_wakes() -> u32;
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
static MUTEX: lock::Mutex<u32> = lock::Mutex::new(0);
fn main() {
    let guard = MUTEX.lock();
    let worker = std::thread::spawn(|| {
        os::set_errno(34); // ERANGE before a deliberately failing futex wait.
        let mut held = MUTEX.lock();
        assert_eq!(os::errno(), 34, "wait must preserve errno");
        *held += 1;
    });
    // SAFETY: the linked shim reads its live atomic counter without retaining
    // arguments or exposing any mutable state to Rust.
    while unsafe { os::fixture_waits() } == 0 {
        std::thread::yield_now();
    }
    os::set_errno(33); // EDOM before the contended unlock's wake.
    drop(guard);
    assert_eq!(os::errno(), 33, "wake must preserve errno");
    worker.join().unwrap();
    assert_eq!(*MUTEX.lock(), 1);
    // SAFETY: the linked shim reads its live atomic counter with no arguments.
    assert!(unsafe { os::fixture_wakes() } > 0);
    for threads in [2, 8, 16] {
        let shared = lock::Mutex::new((0u64, !0u64));
        std::thread::scope(|scope| {
            for thread in 0..threads {
                let shared = &shared;
                scope.spawn(move || {
                    for iteration in 0..2000 {
                        os::set_errno(34);
                        let mut held = shared.lock();
                        assert_eq!(os::errno(), 34);
                        assert_eq!(held.0, !held.1, "mutual exclusion lost");
                        held.0 += 1;
                        held.1 = !held.0;
                        if (iteration + thread) % 257 == 0 {
                            // Longer holders exercise the futex fallback and
                            // wake chain, including more waiters than host CPUs.
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        os::set_errno(33);
                        drop(held);
                        assert_eq!(os::errno(), 33);
                    }
                });
            }
        });
        assert_eq!(shared.lock().0, threads * 2000);
    }
}
