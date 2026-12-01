//! Atomic transitions on the packed process lifecycle options.
#![forbid(unsafe_code)]
use crate::os;
use core::sync::atomic::{AtomicU32, Ordering};

pub const GC_SHIFT: u32 = 0;
pub const ZERO_SHIFT: u32 = 2;
pub const PRIV_SHIFT: u32 = 4;

pub fn choose(options: &AtomicU32, shift: u32, enabled: bool) -> Result<(), i32> {
    let mut previous = options.load(Ordering::Acquire);
    loop {
        if (previous >> shift) & 3 != 0 {
            return Err(os::EALREADY);
        }
        if enabled
            && ((shift == GC_SHIFT && (previous >> ZERO_SHIFT) & 3 == 2)
                || (shift == ZERO_SHIFT && (previous >> GC_SHIFT) & 3 == 2))
        {
            return Err(os::EINVAL);
        }
        let selection = if enabled { 2 } else { 1 };
        match options.compare_exchange_weak(
            previous,
            previous | (selection << shift),
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return Ok(()),
            Err(value) => previous = value,
        }
    }
}

pub fn publish_privileged(options: &AtomicU32, selected: u32) -> Result<(), i32> {
    let mut previous = options.load(Ordering::Acquire);
    loop {
        if (previous >> PRIV_SHIFT) & 3 != 0 {
            return Err(os::EALREADY);
        }
        match options.compare_exchange_weak(
            previous,
            previous | selected,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return Ok(()),
            Err(value) => previous = value,
        }
    }
}
