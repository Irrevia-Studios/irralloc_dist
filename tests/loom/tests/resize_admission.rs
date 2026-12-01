//! Check the production resize protocol under a modeled total atomic order.

extern crate self as core;

mod sync {
    pub mod atomic {
        use loom::sync::{Arc, Condvar, Mutex};
        pub use std::sync::atomic::Ordering;

        // Loom treats SeqCst accesses as AcqRel. Model the single total order
        // the actual Rust atomics provide, and require it at each call site.
        pub struct Memory {
            words: Mutex<[u32; 3]>,
            changed: Condvar,
        }

        impl Memory {
            pub fn new() -> Arc<Self> {
                Arc::new(Self {
                    words: Mutex::new([0; 3]),
                    changed: Condvar::new(),
                })
            }
        }

        pub struct AtomicU32 {
            memory: Arc<Memory>,
            index: usize,
        }

        impl AtomicU32 {
            pub fn new(memory: &Arc<Memory>, index: usize) -> Self {
                Self {
                    memory: Arc::clone(memory),
                    index,
                }
            }

            pub fn load(&self, order: Ordering) -> u32 {
                assert_eq!(order, Ordering::SeqCst);
                self.memory.words.lock().unwrap()[self.index]
            }

            pub fn store(&self, value: u32, order: Ordering) {
                assert_eq!(order, Ordering::SeqCst);
                self.memory.words.lock().unwrap()[self.index] = value;
            }

            pub fn try_update(
                &self,
                success: Ordering,
                failure: Ordering,
                update: impl FnOnce(u32) -> Option<u32>,
            ) -> Result<u32, u32> {
                assert_eq!(success, Ordering::SeqCst);
                assert_eq!(failure, Ordering::Relaxed);
                let mut words = self.memory.words.lock().unwrap();
                let word = &mut words[self.index];
                let before = *word;
                *word = update(before).ok_or(before)?;
                Ok(before)
            }

            pub fn fetch_sub(&self, amount: u32, order: Ordering) -> u32 {
                assert_eq!(order, Ordering::SeqCst);
                let mut words = self.memory.words.lock().unwrap();
                let word = &mut words[self.index];
                let before = *word;
                *word = before
                    .checked_sub(amount)
                    .expect("unmatched resize release");
                before
            }

            pub fn wait(&self, expected: u32) {
                let words = self.memory.words.lock().unwrap();
                if words[self.index] == expected {
                    drop(self.memory.changed.wait(words).unwrap());
                }
            }

            pub fn wake(&self) {
                let _words = self.memory.words.lock().unwrap();
                self.memory.changed.notify_all();
            }
        }
    }
}

mod futex {
    use crate::sync::atomic::AtomicU32;

    pub fn wait(word: &AtomicU32, expected: u32) {
        word.wait(expected);
    }

    pub fn wake(word: &AtomicU32, count: u32) {
        assert_eq!(count, i32::MAX.cast_unsigned());
        word.wake();
    }
}

mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }
}

#[path = "../../../src/resize_admission.rs"]
mod admission;

use loom::{
    sync::{Arc, Mutex},
    thread,
};
use sync::atomic::{AtomicU32, Memory, Ordering};

#[derive(Default)]
struct Observation {
    preparing: bool,
    moving: [bool; 2],
}

#[test]
fn fork_drain_excludes_movers_in_both_shards_until_reopen() {
    let mut model = loom::model::Builder::new();
    model.preemption_bound = Some(2);
    model.check(|| {
        let memory = Memory::new();
        let fork = Arc::new(AtomicU32::new(&memory, 0));
        let shards = [1, 2].map(|i| Arc::new(AtomicU32::new(&memory, i)));
        let observation = Arc::new(Mutex::new(Observation::default()));
        let movers = [0, 1].map(|i| {
            let fork = Arc::clone(&fork);
            let shard = Arc::clone(&shards[i]);
            let observation = Arc::clone(&observation);
            thread::spawn(move || {
                if !admission::try_enter(&fork, &shard) {
                    admission::wait_open(&fork);
                    assert!(admission::try_enter(&fork, &shard));
                }
                {
                    let mut observed = observation.lock().unwrap();
                    assert!(!observed.preparing);
                    observed.moving[i] = true;
                }
                thread::yield_now();
                {
                    let mut observed = observation.lock().unwrap();
                    assert!(!observed.preparing);
                    observed.moving[i] = false;
                }
                admission::leave(&fork, &shard);
            })
        });

        admission::close_and_drain(&fork, shards.iter().map(Arc::as_ref));
        {
            let mut observed = observation.lock().unwrap();
            assert_eq!(observed.moving, [false; 2]);
            observed.preparing = true;
        }
        for shard in &shards {
            assert!(!admission::try_enter(&fork, shard));
        }
        thread::yield_now();
        observation.lock().unwrap().preparing = false;
        admission::reopen(&fork);

        for mover in movers {
            mover.join().unwrap();
        }
        assert_eq!(fork.load(Ordering::SeqCst), 0);
        for shard in &shards {
            assert_eq!(shard.load(Ordering::SeqCst), 0);
        }
    });
}
