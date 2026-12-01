//! Indirect-call code-generation fixture linked only into a test allocator DSO.
#![no_std]
#![deny(unsafe_code)]

// Export attributes expose the fixture through the test-only linker map.
// Only these attributes need allowances; the fixture has no unsafe blocks.
// SAFETY: each fixed symbol name is unique to this test-only rlib.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn irralloc_cfi_fixture_invoke(
    callback: extern "C" fn(usize) -> usize,
    value: usize,
) -> usize {
    core::hint::black_box(callback)(value)
}

// SAFETY: this fixed symbol name is unique to this test-only rlib.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn irralloc_cfi_fixture_good(value: usize) -> usize {
    value + 7
}

// SAFETY: this fixed symbol name is unique to this test-only rlib.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn irralloc_cfi_fixture_other(value: usize) -> usize {
    value + 9
}

// SAFETY: this fixed symbol name is unique to this test-only rlib.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn irralloc_cfi_fixture_wrong(value: f64) -> f64 {
    value + 7.0
}

// LTO must see the valid functions' addresses taken inside the DSO. Merely
// exporting a symbol does not make it an eligible indirect-call target.
// SAFETY: this fixed symbol name is unique to this test-only rlib.
#[cfg(not(irralloc_cfi_no_targets))]
#[allow(unsafe_code)]
#[used]
#[unsafe(no_mangle)]
pub static irralloc_cfi_fixture_targets: [extern "C" fn(usize) -> usize; 2] =
    [irralloc_cfi_fixture_good, irralloc_cfi_fixture_other];

// Keep the mismatched function address-taken too, with its real signature.
// SAFETY: this fixed symbol name is unique to this test-only rlib.
#[cfg(not(irralloc_cfi_no_targets))]
#[allow(unsafe_code)]
#[used]
#[unsafe(no_mangle)]
pub static irralloc_cfi_fixture_wrong_targets: [extern "C" fn(f64) -> f64; 1] =
    [irralloc_cfi_fixture_wrong];
