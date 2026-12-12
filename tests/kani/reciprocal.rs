//! Verify representative upstream reciprocals in the vendor crate's 2015 edition.

extern crate core;

#[allow(
    absolute_paths_not_starting_with_crate,
    dead_code,
    keyword_idents_2024,
    trivial_numeric_casts,
    unnameable_types,
    unused_attributes,
    reason = "Keep the selected upstream Rust 2015 module and its unexposed sibling types unchanged."
)]
#[path = "../../vendor/strength-reduce/src/lib.rs"]
mod strength_reduce;
// The upstream 2015 module imports these names from the crate root.
#[allow(
    dead_code,
    reason = "Expose the multiplication functions used by the upstream module."
)]
#[path = "../../vendor/strength-reduce/src/long_multiplication.rs"]
mod long_multiplication;
pub use self::strength_reduce::StrengthReducedU64;

#[kani::proof]
fn narrow_slot_stride_recovers_the_euclidean_quotient() {
    const STRIDE: u32 = 48;
    let offset = u32::from(kani::any::<u16>() & 4095);
    let high: bool = kani::any();
    let whole = if high {
        u32::MAX / STRIDE - 1 - offset
    } else {
        offset
    };
    let remainder = u32::from(kani::any::<u8>());
    kani::assume(remainder < STRIDE);
    let numerator = whole * STRIDE + remainder;

    assert_eq!(
        numerator / strength_reduce::StrengthReducedU32::new(STRIDE),
        whole
    );
}

#[kani::proof]
fn wide_page_stride_is_exact_for_every_numerator() {
    let numerator: u64 = kani::any();
    assert_eq!(numerator / StrengthReducedU64::new(4096), numerator >> 12);
}

#[kani::proof]
fn wide_slab_stride_recovers_the_euclidean_quotient() {
    const STRIDE: u64 = 49_152;
    let whole = u64::from(kani::any::<u16>());
    let remainder = u64::from(kani::any::<u16>());
    kani::assume(remainder < STRIDE);
    let numerator = whole * STRIDE + remainder;

    assert_eq!(numerator / StrengthReducedU64::new(STRIDE), whole);
}
