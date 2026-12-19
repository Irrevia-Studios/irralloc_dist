#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Compile-time bounds reject invalid configurations before any allocator operation; derived shifts are at most MAX_SHIFT minus four."
)]
#![forbid(unsafe_code)]
include!(concat!(env!("OUT_DIR"), "/config.rs"));
pub const MAX_SHIFT: usize = if EXTENDED_SIZE_CLASSES { 17 } else { 14 };
pub const MAX_SMALL: usize = 1 << MAX_SHIFT;
pub const CANARY: usize = if SLAB_CANARY { 8 } else { 0 };
// Dirty slots are observed only when zeroing is deferred from free to allocation.
pub const TRACK_SLAB_DIRTY: bool = !ZERO_ON_FREE && ZERO_ON_ALLOC;
pub const QUARANTINE_MAX_RANDOM: usize = SLAB_QUARANTINE_RANDOM_LENGTH << (MAX_SHIFT - 4);
#[allow(
    clippy::absurd_extreme_comparisons,
    reason = "The minimum is intentionally zero when this protection is disabled."
)]
pub const QUARANTINE_MAX_QUEUE: usize = if SLAB_QUARANTINE_QUEUE_LENGTH == 0 {
    0
} else {
    let scaled = SLAB_QUARANTINE_QUEUE_LENGTH << (MAX_SHIFT - 4);
    if scaled < SLAB_QUARANTINE_MIN_LENGTH {
        SLAB_QUARANTINE_MIN_LENGTH
    } else {
        scaled
    }
};
pub const HAS_SLAB_QUARANTINE: bool =
    SLAB_QUARANTINE_RANDOM_LENGTH != 0 || SLAB_QUARANTINE_QUEUE_LENGTH != 0;
pub const EMPTY_CACHE: usize = if EXTENDED_SIZE_CLASSES {
    MAX_SMALL
} else {
    MAX_SMALL * 4
};
const fn power_or_zero(n: usize) -> bool {
    n == 0 || n.is_power_of_two()
}
const fn valid_count(n: usize) -> bool {
    n <= 65536
}
const fn valid_multiplier(n: usize) -> bool {
    power_or_zero(n) && valid_count(n)
}
#[allow(
    clippy::absurd_extreme_comparisons,
    reason = "These configuration limits must also compile for permitted zero values."
)]
const _: () = {
    assert!(
        N_ARENA >= 1 && N_ARENA <= 256,
        "invalid config invariant: N_ARENA >= 1 && N_ARENA <= 256"
    );
    assert!(
        CLASS_REGION_SIZE >= 33_554_432 && CLASS_REGION_SIZE <= 1_099_511_627_776,
        "invalid config invariant: CLASS_REGION_SIZE >= 33_554_432 && CLASS_REGION_SIZE <= 1_099_511_627_776"
    );
    assert!(
        CLASS_REGION_SIZE.is_multiple_of(4096),
        "invalid config invariant: CLASS_REGION_SIZE.is_multiple_of(4096)"
    );
    assert!(
        GUARD_SLABS_INTERVAL >= 1 && GUARD_SIZE_DIVISOR >= 1,
        "invalid config invariant: GUARD_SLABS_INTERVAL >= 1 && GUARD_SIZE_DIVISOR >= 1"
    );
    assert!(
        valid_multiplier(SLAB_QUARANTINE_RANDOM_LENGTH),
        "invalid config invariant: valid_multiplier(SLAB_QUARANTINE_RANDOM_LENGTH)"
    );
    assert!(
        valid_multiplier(SLAB_QUARANTINE_QUEUE_LENGTH),
        "invalid config invariant: valid_multiplier(SLAB_QUARANTINE_QUEUE_LENGTH)"
    );
    assert!(
        valid_multiplier(SLAB_QUARANTINE_MIN_LENGTH),
        "invalid config invariant: valid_multiplier(SLAB_QUARANTINE_MIN_LENGTH)"
    );
    assert!(
        valid_count(FREE_SLABS_MIN_REUSE_DELAY),
        "invalid config invariant: valid_count(FREE_SLABS_MIN_REUSE_DELAY)"
    );
    assert!(
        SLAB_SELECTION_WINDOW >= 1 && SLAB_SELECTION_WINDOW <= 64,
        "invalid config invariant: SLAB_SELECTION_WINDOW >= 1 && SLAB_SELECTION_WINDOW <= 64"
    );
    assert!(
        TRUSTED_CANARY_SAMPLE_RATE >= 1 && TRUSTED_CANARY_SAMPLE_RATE <= 1_000_000,
        "trusted canary sample rate must be between 1 and 1000000"
    );
    assert!(
        valid_count(REGION_QUARANTINE_RANDOM_LENGTH) && valid_count(REGION_QUARANTINE_QUEUE_LENGTH),
        "invalid config invariant: valid_count(REGION_QUARANTINE_RANDOM_LENGTH) && valid_count(REGION_QUARANTINE_QUEUE_LENGTH)"
    );
    assert!(
        valid_count(FREE_SLABS_QUARANTINE_RANDOM_LENGTH),
        "invalid config invariant: valid_count(FREE_SLABS_QUARANTINE_RANDOM_LENGTH)"
    );
    assert!(
        !WRITE_AFTER_FREE_CHECK || ZERO_ON_FREE,
        "invalid config invariant: !WRITE_AFTER_FREE_CHECK || ZERO_ON_FREE"
    );
    assert!(
        ISOLATED_TYPES_MAX <= 256,
        "invalid config invariant: ISOLATED_TYPES_MAX <= 256"
    );
    assert!(
        ISOLATED_REGION_SIZE >= 131_072 && ISOLATED_REGION_SIZE <= 1_073_741_824,
        "invalid config invariant: ISOLATED_REGION_SIZE >= 131_072 && ISOLATED_REGION_SIZE <= 1_073_741_824"
    );
    assert!(
        ISOLATED_REGION_SIZE.is_multiple_of(4096),
        "invalid config invariant: ISOLATED_REGION_SIZE.is_multiple_of(4096)"
    );
    assert!(
        ISOLATED_VA_BUDGET <= 1_099_511_627_776,
        "invalid config invariant: ISOLATED_VA_BUDGET <= 1_099_511_627_776"
    );
    assert!(
        GUARDED_SLOTS <= 65536,
        "invalid config invariant: GUARDED_SLOTS <= 65536"
    );
    assert!(
        GUARDED_QUARANTINE_LENGTH == 0 || GUARDED_QUARANTINE_LENGTH < GUARDED_SLOTS,
        "invalid config invariant: GUARDED_QUARANTINE_LENGTH == 0 || GUARDED_QUARANTINE_LENGTH < GUARDED_SLOTS"
    );
    assert!(
        TYPE_METADATA_REGION_SIZE >= 4096 && TYPE_METADATA_REGION_SIZE <= (1usize << 35),
        "invalid config invariant: TYPE_METADATA_REGION_SIZE >= 4096 && TYPE_METADATA_REGION_SIZE <= (1usize << 35)"
    );
    assert!(
        TYPE_METADATA_REGION_SIZE.is_multiple_of(4096),
        "invalid config invariant: TYPE_METADATA_REGION_SIZE.is_multiple_of(4096)"
    );
};
