#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Compile-time geometry bounds class indices, slot products and alignment loops; request rounding uses checked addition."
)]
#![forbid(unsafe_code)]
pub use crate::division::{Divider32, Divider64};
use crate::os;
pub const ARENAS: usize = crate::config::N_ARENA;
pub const CLASSES: usize = if crate::config::EXTENDED_SIZE_CLASSES {
    49
} else {
    37
};
pub const CLASS_REGION: usize = crate::config::CLASS_REGION_SIZE;
pub const REAL_CLASS_REGION: usize = CLASS_REGION * 2;
pub const ARENA_REGION: usize = REAL_CLASS_REGION * CLASSES;
pub const SLAB_REGION: usize = ARENA_REGION * ARENAS;
pub const MAX_SMALL: usize = crate::config::MAX_SMALL;
const LOOKUP_UNITS: usize = MAX_SMALL / 16 + 1;
const fn class_lookup() -> [u8; LOOKUP_UNITS] {
    let mut lookup = [0u8; LOOKUP_UNITS];
    let mut unit = 0;
    let mut class = 0;
    let mut encoded = 0u8;
    while unit < LOOKUP_UNITS {
        while SIZES[class] < unit * 16 {
            class += 1;
            encoded += 1;
        }
        lookup[unit] = encoded;
        unit += 1;
    }
    lookup
}
static CLASS_LOOKUP: [u8; LOOKUP_UNITS] = class_lookup();
pub const fn arena_index(value: usize, count: usize) -> usize {
    value % count
}
pub const SIZES: [usize; 49] = [
    0, 16, 32, 48, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 640, 768, 896,
    1024, 1280, 1536, 1792, 2048, 2560, 3072, 3584, 4096, 5120, 6144, 7168, 8192, 10240, 12288,
    14336, 16384, 20480, 24576, 28672, 32768, 40960, 49152, 57344, 65536, 81920, 98304, 114_688,
    131_072,
];
pub const SLOTS: [usize; 49] = [
    256, 256, 128, 85, 64, 51, 42, 36, 64, 51, 64, 54, 64, 64, 64, 64, 64, 64, 64, 64, 64, 16, 16,
    16, 16, 8, 8, 8, 8, 8, 8, 8, 8, 6, 5, 4, 4, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
];
// Audit the geometry before any narrowing conversion or raw slab access.
// These compile-time checks cost nothing in allocation/free hot paths.
const _: () = {
    assert!(
        SIZES[CLASSES - 1] == MAX_SMALL,
        "invalid geometry invariant: SIZES[CLASSES - 1] == MAX_SMALL"
    );
    assert!(
        crate::config::CANARY < 16,
        "invalid geometry invariant: crate::config::CANARY < 16"
    );
    let mut class = 0;
    while class < CLASSES {
        let size = if class == 0 { 16 } else { SIZES[class] };
        assert!(
            size.is_multiple_of(16),
            "invalid geometry invariant: size.is_multiple_of(16)"
        );
        assert!(
            SLOTS[class] >= 1 && SLOTS[class] <= 256,
            "invalid geometry invariant: SLOTS[class] >= 1 && SLOTS[class] <= 256"
        );
        assert!(
            size * SLOTS[class] + os::PAGE - 1 <= 4_294_967_295,
            "invalid geometry invariant: size * SLOTS[class] + os::PAGE - 1 <= 4_294_967_295"
        );
        if class > 0 {
            assert!(
                SIZES[class] > SIZES[class - 1],
                "invalid geometry invariant: SIZES[class] > SIZES[class - 1]"
            );
        }
        class += 1;
    }
    // aligned_class rounds the request, then chooses the next size class.
    // Every possible selected class must preserve that requested alignment.
    let mut alignment = 32;
    while alignment <= os::PAGE {
        let mut previous = 0;
        let mut class = 1;
        while class < CLASSES {
            let first = (previous / alignment + 1) * alignment;
            if first <= SIZES[class] {
                assert!(
                    SIZES[class].is_multiple_of(alignment),
                    "invalid geometry invariant: SIZES[class].is_multiple_of(alignment)"
                );
            }
            previous = SIZES[class];
            class += 1;
        }
        alignment *= 2;
    }
};
pub const fn adjusted(n: usize) -> Option<usize> {
    if n > usize::MAX / 2 {
        return None;
    }
    if n > 0 && n <= MAX_SMALL {
        n.checked_add(crate::config::CANARY)
    } else {
        Some(n)
    }
}
pub fn small_class(n: usize) -> Option<usize> {
    if n > MAX_SMALL {
        return None;
    }
    // All class boundaries are 16-byte aligned. Rounding within a lookup unit
    // therefore preserves the first class that contains the original request.
    Some(usize::from(CLASS_LOOKUP[n.div_ceil(16)]))
}
pub fn large_size(n: usize) -> Option<usize> {
    let n = n.max(os::PAGE);
    if n > usize::MAX / 2 {
        return None;
    }
    if !crate::config::LARGE_SIZE_CLASSES {
        return os::page(n).filter(|&x| isize::try_from(x).is_ok());
    }
    let log = usize::try_from(usize::BITS - 1 - (n - 1).leading_zeros())
        .unwrap_or_else(|_| os::fatal("invalid size logarithm"));
    os::round(n, 1usize << log.saturating_sub(2)).filter(|&x| isize::try_from(x).is_ok())
}
pub fn aligned_class(n: usize, alignment: usize) -> Option<usize> {
    small_class(os::round(n, alignment)?.max(alignment))
}
