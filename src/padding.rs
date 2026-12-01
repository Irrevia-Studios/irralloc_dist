//! Checks the allocator-owned bytes after an allocation's retained extent.
#![deny(unsafe_op_in_unsafe_fn)]
use crate::{memory, os, types};

/// Check initialized padding while the allocation's owning mutex is held.
///
/// # Safety
/// Metadata access must be open. `base..base + capacity` must be an accessible,
/// initialized allocation retained by this operation. `extent <= capacity`
/// must separate all caller-accessible bytes, including reference-held tails,
/// from padding that callers cannot legally access. `handle` is the original
/// permanent type/entry record. No payload borrow may overlap the padding.
pub unsafe fn check(base: usize, extent: usize, capacity: usize, handle: usize) {
    let length = capacity
        .checked_sub(extent)
        .unwrap_or_else(|| os::fatal("invalid allocation padding extent"));
    if length == 0
        // SAFETY: the owning lock retains the original permanent record and
        // metadata access is open. Only an explicit bounds claim exempts it.
        || !unsafe { types::padding_check_required(handle) }
    {
        return;
    }
    // SAFETY: the owning lock stabilizes accessible initialized storage. The
    // checked tail is disjoint from every live/retained caller payload, and the
    // slice is bounded by capacity without reading the following canary/guard.
    let bytes = unsafe { core::slice::from_raw_parts(os::ptr(base + extent), length) };
    if !memory::all_zero(bytes) {
        os::fatal("allocation padding corrupted");
    }
}
