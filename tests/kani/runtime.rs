//! Verify process policy and accounting with a modeled monotonic clock.

#[allow(
    dead_code,
    reason = "Only policy selection and accounting run in this harness."
)]
#[path = "../../src/runtime.rs"]
mod runtime;

#[allow(
    dead_code,
    reason = "The modeled status calls acquire the lock directly."
)]
#[path = "../../src/lock.rs"]
mod lock;

mod futex {
    use core::sync::atomic::AtomicU32;

    pub fn wait(_: &AtomicU32, _: u32) {
        unreachable!("sequential status model cannot wait for the mutex");
    }

    pub fn wake(_: &AtomicU32, _: u32) {
        unreachable!("sequential status model has no mutex waiters");
    }
}

mod os {
    use core::sync::atomic::{AtomicU64, Ordering};

    pub const EINVAL: i32 = 22;
    pub const EALREADY: i32 = 114;
    pub static TIME: AtomicU64 = AtomicU64::new(0);

    pub fn monotonic_seconds() -> u64 {
        TIME.load(Ordering::Relaxed)
    }
}

#[kani::proof]
#[kani::unwind(3)]
fn lifecycle_choices_are_write_once_and_cannot_both_enable() {
    let gc_first: bool = kani::any();
    let first_enabled: bool = kani::any();
    let second_enabled: bool = kani::any();
    let (choose_first, choose_second, first, second): (
        fn(bool) -> Result<(), i32>,
        fn(bool) -> Result<(), i32>,
        fn() -> bool,
        fn() -> bool,
    ) = if gc_first {
        (
            runtime::configure_gc,
            runtime::configure_zero_retired,
            runtime::compiler_managed,
            runtime::zero_retired,
        )
    } else {
        (
            runtime::configure_zero_retired,
            runtime::configure_gc,
            runtime::zero_retired,
            runtime::compiler_managed,
        )
    };

    assert_eq!(choose_first(first_enabled), Ok(()));
    assert_eq!(choose_first(!first_enabled), Err(os::EALREADY));
    if first_enabled && second_enabled {
        assert_eq!(choose_second(true), Err(os::EINVAL));
        assert_eq!(choose_second(false), Ok(()));
    } else {
        assert_eq!(choose_second(second_enabled), Ok(()));
    }
    assert_eq!(choose_second(second_enabled), Err(os::EALREADY));
    assert_eq!(first(), first_enabled);
    assert_eq!(second(), !first_enabled && second_enabled);
}

#[kani::proof]
#[kani::unwind(3)]
fn privileged_flags_publish_as_one_permanent_selection() {
    let invalid: u32 = kani::any();
    let flags: u32 = kani::any();
    let later: u32 = kani::any();
    kani::assume(invalid > runtime::PRIVILEGED_FLAGS && flags <= runtime::PRIVILEGED_FLAGS);
    assert_eq!(
        runtime::activate_privileged_with_flags(invalid),
        Err(os::EINVAL)
    );
    assert!(!runtime::privileged());

    assert_eq!(runtime::activate_privileged_with_flags(flags), Ok(()));
    let expected_error = if later <= runtime::PRIVILEGED_FLAGS {
        os::EALREADY
    } else {
        os::EINVAL
    };
    assert_eq!(
        runtime::activate_privileged_with_flags(later),
        Err(expected_error)
    );
    assert!(runtime::privileged());
    assert_eq!(runtime::privileged_flags(), flags);
    assert_eq!(runtime::force_guard(), flags & runtime::GUARD_OPT_OUT == 0);
    assert_eq!(
        runtime::trusted_checks_forced(),
        flags & runtime::TRUSTED_OPT_OUT != 0
    );
}

#[kani::proof]
#[kani::unwind(3)]
fn retirement_and_allocation_accounting_saturate_independently() {
    let [first_claim, second_claim]: [usize; 2] = kani::any();
    let [first_retirement, second_retirement]: [usize; 2] = kani::any();
    runtime::allocated(first_claim);
    runtime::retired(first_retirement);
    runtime::allocated(second_claim);
    runtime::retired(second_retirement);

    let status = runtime::status();
    assert_eq!(
        u128::from(status.allocated_bytes),
        (first_claim as u128 + second_claim as u128).min(u128::from(u64::MAX))
    );
    assert_eq!(
        u128::from(status.retired_bytes),
        (first_retirement as u128 + second_retirement as u128).min(u128::from(u64::MAX))
    );
    assert_eq!(status.restart_recommended, 0);
}

#[kani::proof]
#[kani::unwind(5)]
fn guard_attempts_and_fallbacks_are_counted_separately() {
    let fallbacks: [bool; 4] = kani::any();
    for fallback in fallbacks {
        runtime::guard_attempt();
        if fallback {
            runtime::guard_fallback();
        }
    }

    let status = runtime::status();
    assert_eq!(status.guard_attempts, 4);
    assert_eq!(
        status.guard_fallbacks,
        fallbacks.into_iter().map(u64::from).sum::<u64>()
    );
    assert_eq!(status.allocated_bytes, 0);
    assert_eq!(status.retired_bytes, 0);
}

fn recommendation_after_observation_window() -> u64 {
    use core::sync::atomic::Ordering::Relaxed;

    os::TIME.store(301, Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(361, Relaxed);
    runtime::status().restart_recommended
}

#[kani::proof]
#[kani::unwind(3)]
fn slab_pressure_uses_rounded_capacity_and_material_waste_thresholds() {
    use core::sync::atomic::Ordering::Relaxed;

    let created: usize = kani::any();
    let capacity: usize = kani::any();
    let retired: usize = kani::any();
    kani::assume(capacity >= 4096 && created <= capacity);
    kani::assume(retired < 16 << 40);

    os::TIME.store(1, Relaxed);
    assert_eq!(runtime::activate_privileged(false), Ok(()));
    runtime::allocated(retired);
    runtime::retired(retired);
    runtime::note_slab_pressure(created, capacity);

    let pressured = 4 * created as u128 >= 3 * capacity as u128;
    let material = retired >= 1 << 30 || 8 * retired as u128 + 7 >= capacity as u128;
    assert_eq!(
        recommendation_after_observation_window(),
        u64::from(pressured && material)
    );
}

#[kani::proof]
#[kani::unwind(3)]
fn absolute_pressure_needs_both_retired_bytes_and_the_retirement_ratio() {
    use core::sync::atomic::Ordering::Relaxed;

    let allocated: usize = kani::any();
    let retired: usize = kani::any();
    os::TIME.store(1, Relaxed);
    assert_eq!(runtime::activate_privileged(false), Ok(()));
    runtime::allocated(allocated);
    runtime::retired(retired);

    let excessive = retired >= 16 << 40 && 4 * retired as u128 >= 3 * allocated as u128;
    assert_eq!(
        recommendation_after_observation_window(),
        u64::from(excessive)
    );
}

#[kani::proof]
#[kani::unwind(3)]
fn sustained_waste_flag_uses_the_age_and_observation_windows() {
    use core::sync::atomic::Ordering;
    let activated_at: u64 = kani::any();
    let age: u64 = kani::any();
    let advance: u64 = kani::any();
    kani::assume(age <= 600 && advance <= 120);
    kani::assume(activated_at <= u64::MAX - age - advance);

    os::TIME.store(activated_at, Ordering::Relaxed);
    assert_eq!(runtime::activate_privileged(false), Ok(()));
    runtime::allocated(1 << 30);
    runtime::retired(1 << 30);
    runtime::note_slab_pressure(3 << 30, 4 << 30);

    os::TIME.store(activated_at + age, Ordering::Relaxed);
    assert_eq!(runtime::activate_privileged(true), Err(os::EALREADY));
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(activated_at + age + advance, Ordering::Relaxed);
    assert_eq!(
        runtime::status().restart_recommended,
        u64::from(age >= 300 && advance >= 60)
    );
}

#[kani::proof]
#[kani::unwind(3)]
fn interrupted_waste_resets_observation_before_recommendation_latches() {
    use core::sync::atomic::Ordering;
    let since: u64 = kani::any();
    kani::assume((301..=600).contains(&since));

    os::TIME.store(1, Ordering::Relaxed);
    assert_eq!(runtime::activate_privileged(false), Ok(()));
    runtime::allocated(4 << 30);
    runtime::retired(3 << 30);
    runtime::note_slab_pressure(6 << 30, 8 << 30);
    os::TIME.store(since, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);

    runtime::allocated(4 << 30);
    os::TIME.store(since + 60, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);

    runtime::retired(3 << 30);
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(since + 119, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 0);
    os::TIME.store(since + 120, Ordering::Relaxed);
    assert_eq!(runtime::status().restart_recommended, 1);

    runtime::allocated(4 << 30);
    assert_eq!(runtime::status().restart_recommended, 1);
}
