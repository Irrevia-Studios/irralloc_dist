//! Model the registration and first-use race in the production claim protocol.

// Resolve the production module's atomic import to Loom in this test crate.
extern crate self as core;
mod sync {
    pub mod atomic {
        pub use loom::sync::atomic::{AtomicU32, Ordering};
    }
}

#[allow(dead_code, reason = "This model selects the atomic claim protocol.")]
#[path = "../../../src/access_policy.rs"]
mod access_policy;

mod config {
    pub const TRUSTED_CANARY_SAMPLE_RATE: usize = 1;
}

mod os {
    pub const EINVAL: i32 = 22;
    pub const EBUSY: i32 = 16;
    pub const EALREADY: i32 = 114;
}

mod random {
    pub struct Random;

    impl Random {
        pub fn uniform(&mut self, _: usize) -> usize {
            unreachable!("claim registration does not sample randomness");
        }
    }
}

use loom::{sync::Arc, thread};
use sync::atomic::AtomicU32;

#[test]
fn first_use_permanently_selects_the_claims() {
    loom::model(|| {
        let state = Arc::new(AtomicU32::new(0));
        let registering = Arc::clone(&state);
        let claims = access_policy::ALL;
        let worker = thread::spawn(move || access_policy::register(&registering, claims));

        access_policy::start(&state);
        let selected = access_policy::selected(&state);

        match worker.join().unwrap() {
            Ok(()) => {
                assert_eq!(selected, claims);
                assert_eq!(access_policy::register(&state, claims), Ok(()));
                assert_eq!(access_policy::register(&state, 0), Err(os::EALREADY));
            }
            Err(error) => {
                assert_eq!(error, os::EBUSY);
                assert_eq!(selected, 0);
                assert_eq!(access_policy::register(&state, claims), Err(os::EBUSY));
            }
        }
        assert_eq!(access_policy::selected(&state), selected);
    });
}

#[test]
fn competing_registrations_agree_with_first_use() {
    loom::model(|| {
        let state = Arc::new(AtomicU32::new(0));
        let workers = [access_policy::BOUNDS, access_policy::ALL].map(|claims| {
            let state = Arc::clone(&state);
            thread::spawn(move || (claims, access_policy::register(&state, claims)))
        });

        access_policy::start(&state);
        let selected = access_policy::selected(&state);

        for worker in workers {
            let (claims, result) = worker.join().unwrap();
            let expected = if selected == 0 {
                Err(os::EBUSY)
            } else if selected == claims {
                Ok(())
            } else {
                Err(os::EALREADY)
            };
            assert_eq!(result, expected);
        }
        access_policy::start(&state);
        assert_eq!(access_policy::selected(&state), selected);
    });
}
