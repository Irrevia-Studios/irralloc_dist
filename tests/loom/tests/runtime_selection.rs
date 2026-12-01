//! Explore concurrent choices on the production packed options word.

extern crate self as core;
mod sync {
    pub mod atomic {
        pub use loom::sync::atomic::{AtomicU32, Ordering};
    }
}

#[path = "../../../src/runtime_selection.rs"]
mod selection;

mod os {
    pub const EINVAL: i32 = 22;
    pub const EALREADY: i32 = 114;
}

use loom::{sync::Arc, thread};
use selection::{GC_SHIFT, PRIV_SHIFT, ZERO_SHIFT};
use sync::atomic::{AtomicU32, Ordering};

#[test]
fn concurrent_modes_preserve_write_once_and_exclusion() {
    for gc in [false, true] {
        for zero in [false, true] {
            loom::model(move || {
                let options = Arc::new(AtomicU32::new(0));
                let worker = Arc::clone(&options);
                let gc_result = thread::spawn(move || selection::choose(&worker, GC_SHIFT, gc));
                let zero_result = selection::choose(&options, ZERO_SHIFT, zero);
                let gc_result = gc_result.join().unwrap();

                if gc && zero {
                    assert!(matches!(
                        (gc_result, zero_result),
                        (Ok(()), Err(os::EINVAL)) | (Err(os::EINVAL), Ok(()))
                    ));
                } else {
                    assert_eq!((gc_result, zero_result), (Ok(()), Ok(())));
                }
                let selected = options.load(Ordering::Acquire);
                for (shift, enabled, result) in
                    [(GC_SHIFT, gc, gc_result), (ZERO_SHIFT, zero, zero_result)]
                {
                    let expected = if result.is_ok() {
                        1 + u32::from(enabled)
                    } else {
                        0
                    };
                    assert_eq!((selected >> shift) & 3, expected);
                    if result.is_ok() {
                        assert_eq!(
                            selection::choose(&options, shift, !enabled),
                            Err(os::EALREADY)
                        );
                    }
                }
            });
        }
    }
}

#[test]
fn privileged_publication_preserves_concurrent_mode_choices() {
    loom::model(|| {
        let options = Arc::new(AtomicU32::new(0));
        let words = [1 << PRIV_SHIFT, (2 << PRIV_SHIFT) | (1 << 6)];
        let workers = words.map(|word| {
            let options = Arc::clone(&options);
            thread::spawn(move || (word, selection::publish_privileged(&options, word)))
        });
        assert_eq!(selection::choose(&options, GC_SHIFT, true), Ok(()));
        let selected = options.load(Ordering::Acquire);
        assert_eq!((selected >> GC_SHIFT) & 3, 2);

        let mut winners = 0;
        let mut winning_word = 0;
        for worker in workers {
            let (word, result) = worker.join().unwrap();
            if result.is_ok() {
                winners += 1;
                winning_word = word;
            } else {
                assert_eq!(result, Err(os::EALREADY));
            }
        }
        assert_eq!(winners, 1);
        assert_eq!(
            options.load(Ordering::Acquire),
            winning_word | (2 << GC_SHIFT)
        );
    });
}
