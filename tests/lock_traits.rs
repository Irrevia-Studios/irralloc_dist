#[path = "../src/futex.rs"]
mod futex;
#[allow(dead_code)]
#[path = "../src/lock.rs"]
mod lock;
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
fn needs_send<T: Send>() {}
fn needs_sync<T: Sync>() {}
fn main() {
    #[cfg(fixture_send)]
    needs_send::<lock::Guard<'static, ()>>();
    #[cfg(fixture_sync)]
    needs_sync::<lock::Guard<'static, core::cell::Cell<u32>>>();
    #[cfg(fixture_unlock)]
    {
        let mutex = lock::Mutex::new(0u32);
        let _guard = mutex.lock();
        mutex.unlock();
    }
}
