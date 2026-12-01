//! Cached reciprocal division through a pinned, safe Rust implementation.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Nonzero reciprocal divisors are checked before floor division; supported Linux LP64 makes quotient widths identical."
)]
#![forbid(unsafe_code)]
use crate::os;
use strength_reduce::{StrengthReducedU32, StrengthReducedU64};

#[derive(Clone, Copy)]
pub struct Divider32 {
    inner: StrengthReducedU32,
}
#[derive(Clone, Copy)]
pub struct Divider64 {
    inner: StrengthReducedU64,
}
// The pinned upstream types contain only integer fields. Zero-filled mmap
// storage is a valid Rust representation; get()==0 marks an uninitialized
// divider. Do not use it for arithmetic until Class::initialize sets it.
impl Divider32 {
    pub fn new(d: u32) -> Self {
        if d == 0 {
            os::fatal("zero divisor")
        }
        Self {
            inner: StrengthReducedU32::new(d),
        }
    }
    pub fn divide(&self, n: u32) -> usize {
        if self.inner.get() == 0 {
            os::fatal("uninitialized divider")
        }
        usize::try_from(n / self.inner).unwrap_or_else(|_| os::fatal("unsupported integer width"))
    }
}
impl Divider64 {
    pub fn new(d: u64) -> Self {
        if d == 0 {
            os::fatal("zero divisor")
        }
        Self {
            inner: StrengthReducedU64::new(d),
        }
    }
    pub fn divide(&self, n: usize) -> usize {
        if self.inner.get() == 0 {
            os::fatal("uninitialized divider")
        }
        usize::try_from(
            u64::try_from(n).unwrap_or_else(|_| os::fatal("unsupported integer width"))
                / self.inner,
        )
        .unwrap_or_else(|_| os::fatal("unsupported integer width"))
    }
}
