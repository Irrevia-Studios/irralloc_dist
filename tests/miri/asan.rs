//! AddressSanitizer shadow controls for the standalone allocator model.

use crate::{os, padding, sampling, slab};
use std::{hint::black_box, ops::Range};

const SHADOW_GRANULE: usize = 8;

unsafe extern "C" {
    fn __asan_poison_memory_region(address: *const u8, length: usize);
    fn __asan_unpoison_memory_region(address: *const u8, length: usize);
    fn __asan_region_is_poisoned(address: *const u8, length: usize) -> *const u8;
}

/// # Safety
/// The extent must be host-allocated, live and exclusively controlled for
/// shadow updates. The start must be shadow-granule aligned. Poisoning
/// requires a whole number of granules.
pub unsafe fn set_accessible(pointer: *mut u8, length: usize, accessible: bool) {
    assert!(pointer.addr().is_multiple_of(SHADOW_GRANULE));
    if accessible {
        // SAFETY: the supplied interval belongs to this live host allocation.
        unsafe { __asan_unpoison_memory_region(pointer, length) };
    } else {
        assert!(length.is_multiple_of(SHADOW_GRANULE));
        // SAFETY: whole granules lie within the supplied live host allocation.
        unsafe { __asan_poison_memory_region(pointer, length) };
    }
}

struct Restore(*mut u8, usize);

impl Drop for Restore {
    fn drop(&mut self) {
        // SAFETY: the scoped check exclusively owns shadow updates and leaves
        // this host extent mapped until the restore completes.
        unsafe { set_accessible(self.0, self.1, true) };
    }
}

/// # Safety
/// The entire extent must already be accessible in a single live modeled
/// mapping. The caller owns it exclusively during the check, which must leave
/// the mapping and its shadow permissions otherwise unchanged.
unsafe fn restrict(base: *mut u8, length: usize, allowed: Range<usize>, check: impl FnOnce()) {
    assert!(allowed.start <= allowed.end && allowed.end <= length);
    assert!(allowed.start.is_multiple_of(SHADOW_GRANULE));
    // SAFETY: the whole interval is live and the caller controls the shadow.
    unsafe {
        assert!(__asan_region_is_poisoned(base, length).is_null());
        set_accessible(base, length, false);
    }
    let _restore = Restore(base, length);
    if !allowed.is_empty() {
        // SAFETY: the aligned window is contained in the same live allocation.
        unsafe { set_accessible(base.wrapping_add(allowed.start), allowed.len(), true) };
    }
    check();
}

fn mode() -> Option<String> {
    std::env::args().nth(1)
}

/// # Safety
/// The offset must land in live host backing storage whose shadow is poisoned.
/// The intentional read is an expected-failure probe in a separate process.
unsafe fn rejected_read(pointer: *mut u8, offset: usize) -> ! {
    // Intentionally dereference a pointer into a poisoned logical region.
    unsafe {
        black_box(
            black_box(pointer)
                .wrapping_add(black_box(offset))
                .read_volatile(),
        )
    };
    panic!("AddressSanitizer missed a poisoned read");
}

/// # Safety
/// The pointer must address backing storage retained by the mapping model
/// after the allocator revokes access. The named probe intentionally reads it.
pub unsafe fn check_revoked(pointer: *mut u8, probe: &str) {
    // SAFETY: the model keeps the backing allocation live through cleanup.
    assert_eq!(unsafe { __asan_region_is_poisoned(pointer, 1) }, pointer);
    if mode().as_deref() == Some(probe) {
        // SAFETY: the host mapping remains live and its first byte is poisoned.
        unsafe { rejected_read(pointer, 0) };
    }
}

/// # Safety
/// `slots` must describe every live slot in one exclusively owned slab of
/// `class`, in address order, with no retained references or payload borrows.
pub unsafe fn slab_bounds(class: &mut slab::Class, slots: &[usize]) {
    let middle = slots.len() / 2;
    let base = os::ptr(slots[0]);
    let target = slots[middle];
    let offset = target - slots[0];
    let length = slots.len() * class.size;
    assert!(middle + 1 < slots.len());
    let capacity = class.capacity();
    let requested = capacity - 2 * SHADOW_GRANULE;
    let pointer = os::ptr(target);
    // SAFETY: all slots are live and contiguous in the fixture's exclusive
    // slab. This exact target payload is initialized through its usable extent.
    let located = unsafe {
        pointer.write_bytes(0x5a, capacity);
        class.locate(target, false)
    };
    // SAFETY: resize uses the same exclusive class access as the lookup. The
    // only permitted payload access is to the newly relinquished tail. The
    // class metadata is in a different mapping and remains accessible.
    unsafe {
        restrict(base, length, offset + requested..offset + capacity, || {
            class.resize_in_place(&located, requested);
            padding::check(target, requested, capacity, 0);
        });
    }
    // SAFETY: shadow access to the live target slot has been restored.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, capacity) };
    assert!(bytes[..requested].iter().all(|&byte| byte == 0x5a));
    assert!(bytes[requested..].iter().all(|&byte| byte == 0));

    let mode = mode();
    let invalid_offset = match mode.as_deref() {
        Some("asan-slot-padding") => requested,
        Some("asan-adjacent-slot") => class.size,
        _ => return,
    };
    // SAFETY: the probe deliberately reads either the padding or a live
    // neighbor from the target pointer. Both addresses are inside host backing
    // storage and excluded by this target's logical access window.
    unsafe {
        restrict(base, length, offset..offset + requested, || {
            rejected_read(pointer, invalid_offset);
        });
    }
}

/// # Safety
/// `address` must be a newly allocated sample from this exclusive pool.
/// The expected-failure probe may release it and terminate the process.
pub unsafe fn sample_probe(samples: &mut sampling::Samples, address: usize) {
    match mode().as_deref() {
        Some("asan-sample-guard") => {
            let pointer = os::ptr(address);
            let guard = os::PAGE - address % os::PAGE;
            // SAFETY: a sample sits between guard pages in this live host
            // reservation. The next page is deliberately poisoned.
            unsafe { rejected_read(pointer, guard) };
        }
        Some("asan-retired-sample") => {
            let pointer = os::ptr(address);
            // SAFETY: this exact live base belongs to the exclusive sample
            // pool and holds no reference. Free protects its modeled page.
            unsafe {
                samples.free(address, None, None);
                rejected_read(pointer, 0);
            }
        }
        _ => {}
    }
}
