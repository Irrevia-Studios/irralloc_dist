#![no_std]
use core::ffi::c_int;
unsafe extern "C" {
    fn abort() -> !;
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: libc abort has no preconditions and never returns.
    unsafe { abort() }
}
#[unsafe(no_mangle)]
pub extern "C" fn rust_callback(value: usize) -> usize {
    value + 7
}
#[unsafe(no_mangle)]
pub extern "C" fn rust_wrong(value: f64) -> f64 {
    value + 7.0
}
#[unsafe(no_mangle)]
pub extern "C" fn rust_invoke(callback: extern "C" fn(usize) -> usize, value: usize) -> usize {
    core::hint::black_box(callback)(value)
}
#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() -> c_int {
    // SAFETY: abort has no preconditions; unwinding is unsupported here.
    unsafe { abort() }
}
