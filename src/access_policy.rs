//! Immutable compiler claims selected before a type's first allocation route.
#![forbid(unsafe_code)]
use crate::{config, os, random::Random};
use core::sync::atomic::{AtomicU32, Ordering};

pub const BOUNDS: u32 = 1;
pub const LIFETIME: u32 = 2;
pub const USAGE_COVERAGE: u32 = 4;
pub const ALL: u32 = BOUNDS | LIFETIME | USAGE_COVERAGE;
const REGISTERED: u32 = 8;
const STARTED: u32 = 16;

pub const fn valid(mask: u32) -> bool {
    mask & !ALL == 0
}

/// Only complete claims qualify for the lottery; every other mask fails closed.
/// Each eligible lookup draws afresh from its allocation lock's RNG stream.
pub fn active_canary_required(mask: u32, rng: &mut Random) -> bool {
    mask != ALL || rng.uniform(config::TRUSTED_CANARY_SAMPLE_RATE) == 0
}

pub const fn uncounted(mask: u32) -> bool {
    mask & LIFETIME != 0
}

pub const fn covered(mask: u32) -> bool {
    mask & USAGE_COVERAGE != 0
}

pub const fn padding_check_required(mask: u32) -> bool {
    !valid(mask) || mask & BOUNDS == 0
}

/// Permanent type-owned slabs have no earlier occupants from another record.
/// This lottery only replaces zero-payload scanning, never erasure or canaries.
pub fn write_after_free_check_required(mask: u32, rng: &mut Random) -> bool {
    !valid(mask)
        || mask & (LIFETIME | USAGE_COVERAGE) != LIFETIME | USAGE_COVERAGE
        || rng.uniform(config::TRUSTED_CANARY_SAMPLE_RATE) == 0
}

pub fn register(state: &AtomicU32, mask: u32) -> Result<(), i32> {
    if !valid(mask) {
        return Err(os::EINVAL);
    }
    // Registration and first allocation compete on one permanent atomic.
    // No state returns to zero, so a later generation cannot reopen selection.
    match state.compare_exchange(0, REGISTERED | mask, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(()),
        Err(current) if current & REGISTERED != 0 => {
            if current & ALL == mask {
                Ok(())
            } else {
                Err(os::EALREADY)
            }
        }
        Err(_) => Err(os::EBUSY),
    }
}

pub fn start(state: &AtomicU32) {
    if state.load(Ordering::Acquire) & STARTED == 0 {
        // OR preserves a concurrent successful registration. If this wins
        // first, registration sees STARTED and cannot bless the type's history.
        state.fetch_or(STARTED, Ordering::AcqRel);
    }
}

pub fn selected(state: &AtomicU32) -> u32 {
    state.load(Ordering::Acquire) & ALL
}
