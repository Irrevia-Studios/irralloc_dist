//! Verify safety-check selection and sequential claim registration.

#[path = "../../src/access_policy.rs"]
mod access_policy;

mod config {
    // Both outcomes of a valid sampling draw remain possible.
    pub const TRUSTED_CANARY_SAMPLE_RATE: usize = 2;
}

mod os {
    pub const EINVAL: i32 = 22;
    pub const EBUSY: i32 = 16;
    pub const EALREADY: i32 = 114;
}

mod random {
    pub struct Random {
        pub sampled: bool,
        pub draw: usize,
    }

    impl Random {
        pub fn uniform(&mut self, bound: usize) -> usize {
            assert!(!self.sampled);
            assert_eq!(bound, crate::config::TRUSTED_CANARY_SAMPLE_RATE);
            self.sampled = true;
            self.draw
        }
    }
}

use access_policy::{ALL, BOUNDS, LIFETIME, USAGE_COVERAGE};
use core::sync::atomic::AtomicU32;

#[kani::proof]
fn only_the_required_claims_can_omit_a_safety_check() {
    let mask: u32 = kani::any();
    let draw = usize::from(kani::any::<bool>());
    let complete = mask == ALL;
    let valid = mask <= ALL;
    let bounds = mask & BOUNDS != 0;
    let lifetime = mask & LIFETIME != 0;
    let coverage = mask & USAGE_COVERAGE != 0;

    assert_eq!(access_policy::valid(mask), valid);
    assert_eq!(access_policy::uncounted(mask), lifetime);
    assert_eq!(access_policy::covered(mask), coverage);
    assert_eq!(
        access_policy::padding_check_required(mask),
        !(valid && bounds)
    );

    let mut canary = random::Random {
        sampled: false,
        draw,
    };
    let mut zero_scan = random::Random {
        sampled: false,
        draw,
    };
    assert_eq!(
        access_policy::active_canary_required(mask, &mut canary),
        !complete || draw == 0
    );
    assert_eq!(canary.sampled, complete);
    let may_skip_scan = valid && lifetime && coverage;
    assert_eq!(
        access_policy::write_after_free_check_required(mask, &mut zero_scan),
        !may_skip_scan || draw == 0
    );
    assert_eq!(zero_scan.sampled, may_skip_scan);
}

#[kani::proof]
fn a_registered_mask_survives_first_use_and_other_registrations() {
    let first: u32 = kani::any();
    let later: u32 = kani::any();
    let state = AtomicU32::new(0);
    kani::assume(first <= ALL);

    assert_eq!(access_policy::register(&state, first), Ok(()));
    access_policy::start(&state);
    let expected = if later > ALL {
        Err(os::EINVAL)
    } else if later == first {
        Ok(())
    } else {
        Err(os::EALREADY)
    };
    assert_eq!(access_policy::register(&state, later), expected);
    access_policy::start(&state);
    assert_eq!(access_policy::selected(&state), first);
}

#[kani::proof]
fn first_use_without_registered_claims_stays_unassured() {
    let invalid: u32 = kani::any();
    let later: u32 = kani::any();
    let state = AtomicU32::new(0);
    kani::assume(invalid > ALL && later <= ALL);

    assert_eq!(access_policy::register(&state, invalid), Err(os::EINVAL));
    assert_eq!(state.load(core::sync::atomic::Ordering::Relaxed), 0);
    access_policy::start(&state);
    assert_eq!(access_policy::register(&state, later), Err(os::EBUSY));
    assert_eq!(access_policy::selected(&state), 0);
}
