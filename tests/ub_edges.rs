#![no_std]

unsafe extern "C" {
    fn abort() -> !;
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: libc abort has no preconditions and never returns.
    unsafe { abort() }
}

/// The C harness supplies a live aligned word except in the deliberate
/// precondition-violation mode, which must abort before reading it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rust_read_word(word: *const u64) -> u64 {
    // SAFETY: the positive harness owns an initialized, aligned live word.
    // The negative harness intentionally violates alignment to test the check.
    unsafe { core::ptr::read(core::hint::black_box(word)) }
}

/// The C harness supplies two disjoint two-word ranges except in the deliberate
/// precondition-violation mode, which must abort before copying them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rust_copy_words(source: *const u64, destination: *mut u64) {
    // SAFETY: the positive harness owns initialized, disjoint aligned ranges.
    // The negative harness intentionally overlaps them to test the check.
    unsafe {
        core::ptr::copy_nonoverlapping(
            core::hint::black_box(source),
            core::hint::black_box(destination),
            2,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() -> i32 {
    // SAFETY: abort has no preconditions; unwinding is unsupported here.
    unsafe { abort() }
}
