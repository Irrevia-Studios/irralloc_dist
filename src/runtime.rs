//! Explicit process policy. Each lifecycle choice is irreversible through the API.
#![forbid(unsafe_code)]
#[path = "runtime_selection.rs"]
mod selection;
use crate::os;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use selection::{GC_SHIFT, PRIV_SHIFT, ZERO_SHIFT};

// Two bits each: zero is unselected, one selects false, two selects true.
static OPTIONS: AtomicU32 = AtomicU32::new(0);
static QUIET_INTERIOR: AtomicBool = AtomicBool::new(false);
static GUARD_ATTEMPTS: AtomicU64 = AtomicU64::new(0);
static GUARD_FALLBACKS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED: AtomicU64 = AtomicU64::new(0);
static RETIRED: AtomicU64 = AtomicU64::new(0);
static START: AtomicU64 = AtomicU64::new(0);
static WASTE_SINCE: AtomicU64 = AtomicU64::new(0);
static RESTART: AtomicBool = AtomicBool::new(false);
static PRESSURE: AtomicBool = AtomicBool::new(false);
static MIN_WASTE: AtomicU64 = AtomicU64::new(1 << 30);
const PRIV_TRUSTED_OPT_OUT: u32 = 1 << 6;
pub const GUARD_OPT_OUT: u32 = 1;
pub const TRUSTED_OPT_OUT: u32 = 2;
pub const PRIVILEGED_FLAGS: u32 = GUARD_OPT_OUT | TRUSTED_OPT_OUT;
const MIN_MODE_AGE: u64 = 300;
const WASTE_OBSERVATION_WINDOW: u64 = 60;

pub fn configure_gc(enabled: bool) -> Result<(), i32> {
    selection::choose(&OPTIONS, GC_SHIFT, enabled)
}
pub fn configure_zero_retired(enabled: bool) -> Result<(), i32> {
    selection::choose(&OPTIONS, ZERO_SHIFT, enabled)
}
pub fn activate_privileged(guard_opt_out: bool) -> Result<(), i32> {
    activate_privileged_with_flags(u32::from(guard_opt_out))
}
pub fn activate_privileged_with_flags(flags: u32) -> Result<(), i32> {
    if flags & !PRIVILEGED_FLAGS != 0 {
        return Err(os::EINVAL);
    }
    // Publish the observation origin before the mode bit, including for a fork
    // concurrent with activation. Losing activation callers cannot reset it.
    let _previous = START.compare_exchange(
        0,
        os::monotonic_seconds().max(1),
        Ordering::AcqRel,
        Ordering::Acquire,
    );
    let selection = if flags & GUARD_OPT_OUT == 0 { 2 } else { 1 };
    let selected = (selection << PRIV_SHIFT)
        | if flags & TRUSTED_OPT_OUT != 0 {
            PRIV_TRUSTED_OPT_OUT
        } else {
            0
        };
    selection::publish_privileged(&OPTIONS, selected)
}
pub fn trusted_checks_forced() -> bool {
    OPTIONS.load(Ordering::Acquire) & PRIV_TRUSTED_OPT_OUT != 0
}
pub fn privileged_flags() -> u32 {
    let selected = OPTIONS.load(Ordering::Acquire);
    let guard = match (selected >> PRIV_SHIFT) & 3 {
        0 => return 0,
        1 => GUARD_OPT_OUT,
        _ => 0,
    };
    guard
        | if selected & PRIV_TRUSTED_OPT_OUT != 0 {
            TRUSTED_OPT_OUT
        } else {
            0
        }
}
pub fn compiler_managed() -> bool {
    OPTIONS.load(Ordering::Acquire) & 3 == 2
}
pub fn zero_retired() -> bool {
    (OPTIONS.load(Ordering::Acquire) >> ZERO_SHIFT) & 3 == 2
}
pub fn privileged() -> bool {
    (OPTIONS.load(Ordering::Acquire) >> PRIV_SHIFT) & 3 != 0
}
pub fn force_guard() -> bool {
    (OPTIONS.load(Ordering::Acquire) >> PRIV_SHIFT) & 3 == 2
}
pub fn suppress_interior(suppress: bool) {
    QUIET_INTERIOR.store(suppress, Ordering::Release);
}
pub fn quiet_interior() -> bool {
    QUIET_INTERIOR.load(Ordering::Acquire)
}
fn add(cell: &AtomicU64, bytes: usize) {
    let amount = u64::try_from(bytes).unwrap_or(u64::MAX);
    let _previous = cell.try_update(Ordering::AcqRel, Ordering::Relaxed, |value| {
        Some(value.saturating_add(amount))
    });
}
pub fn allocated(bytes: usize) {
    add(&ALLOCATED, bytes);
}
pub fn retired(bytes: usize) {
    add(&RETIRED, bytes);
    if RETIRED.load(Ordering::Relaxed) >= 16 << 40 {
        PRESSURE.store(true, Ordering::Release);
    }
}
pub fn note_slab_pressure(created: usize, capacity: usize) {
    if privileged() && created >= capacity.saturating_sub(capacity / 4) {
        let minimum = u64::try_from((capacity / 8).min(1 << 30)).unwrap_or(u64::MAX);
        MIN_WASTE.fetch_min(minimum, Ordering::AcqRel);
        PRESSURE.store(true, Ordering::Release);
    }
}
pub fn guard_attempt() {
    add(&GUARD_ATTEMPTS, 1);
}
pub fn guard_fallback() {
    add(&GUARD_FALLBACKS, 1);
}
#[repr(C)]
#[allow(
    clippy::exhaustive_structs,
    unnameable_types,
    reason = "The fixed C status snapshot is exposed through include/irralloc.h."
)]
pub struct PrivilegedStatus {
    pub enabled: u64,
    pub guard_opt_out: u64,
    pub guard_attempts: u64,
    pub guard_fallbacks: u64,
    pub allocated_bytes: u64,
    pub retired_bytes: u64,
    pub restart_recommended: u64,
}
const _: () = assert!(
    core::mem::size_of::<PrivilegedStatus>() == 56
        && core::mem::align_of::<PrivilegedStatus>() == 8,
    "invalid privileged status ABI"
);
pub fn status() -> PrivilegedStatus {
    // Observe retirement before allocation totals to avoid manufacturing waste
    // from an older allocation snapshot after acquiring retirement publication.
    let retired = RETIRED.load(Ordering::Acquire);
    let allocated = ALLOCATED.load(Ordering::Acquire);
    let enabled = privileged();
    let now = if enabled { os::monotonic_seconds() } else { 0 };
    // Start observing sustained waste only after the mode has aged five minutes.
    // Early polling must not consume any of the additional observation minute.
    // Material waste is bounded by the smallest pressured class's capacity.
    let excessive = enabled
        && now.saturating_sub(START.load(Ordering::Acquire)) >= MIN_MODE_AGE
        && PRESSURE.load(Ordering::Acquire)
        && retired >= MIN_WASTE.load(Ordering::Acquire)
        && retired >= allocated.saturating_sub(allocated / 4);
    if excessive {
        let since = WASTE_SINCE.load(Ordering::Acquire);
        if since == 0 {
            let _previous =
                WASTE_SINCE.compare_exchange(0, now, Ordering::AcqRel, Ordering::Acquire);
        } else if now.saturating_sub(since) >= WASTE_OBSERVATION_WINDOW {
            RESTART.store(true, Ordering::Release);
        }
    } else {
        WASTE_SINCE.store(0, Ordering::Release);
    }
    PrivilegedStatus {
        enabled: u64::from(enabled),
        guard_opt_out: u64::from(enabled && !force_guard()),
        guard_attempts: GUARD_ATTEMPTS.load(Ordering::Relaxed),
        guard_fallbacks: GUARD_FALLBACKS.load(Ordering::Relaxed),
        allocated_bytes: allocated,
        retired_bytes: retired,
        restart_recommended: u64::from(RESTART.load(Ordering::Acquire)),
    }
}
