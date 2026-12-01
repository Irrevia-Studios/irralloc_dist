//! Race owner retirement with release of two held references under a model lock.

#[allow(
    dead_code,
    reason = "Only the serialized reference operations participate in this model."
)]
#[path = "../../../src/references.rs"]
mod references;

mod config {
    pub const WARNINGS_ARE_ERRORS: bool = true;
}

mod geometry {
    pub const ARENAS: usize = 1;
}

mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }

    pub fn diagnostic(_: &[u8]) {
        unreachable!("the model releases exactly its held references");
    }
}

mod futex {
    use core::sync::atomic::AtomicU32;

    pub fn wait(_: &AtomicU32, _: u32) {
        unreachable!("the reference model does not drive the fork gate");
    }

    pub fn wake(_: &AtomicU32, _: u32) {
        unreachable!("the reference model does not drive the fork gate");
    }
}

use loom::{
    sync::{Arc, Mutex},
    thread,
};
use references::References;

struct Allocation {
    references: References,
    owner_live: bool,
    held: usize,
    reclaimed: bool,
}

impl Allocation {
    fn check_reclaim(&mut self, reclaim: bool) {
        assert!(!self.reclaimed);
        assert_eq!(reclaim, !self.owner_live && self.held == 0);
        self.reclaimed = reclaim;
    }
}

#[test]
fn owner_and_held_references_reclaim_exactly_once() {
    for compiler_managed in [false, true] {
        loom::model(move || {
            let mut references = References::initial(compiler_managed);
            references.increment();
            references.increment();
            let allocation = Arc::new(Mutex::new(Allocation {
                references,
                owner_live: true,
                held: 2,
                reclaimed: false,
            }));
            let workers = [(); 2].map(|()| {
                let allocation = Arc::clone(&allocation);
                thread::spawn(move || {
                    let mut state = allocation.lock().unwrap();
                    state.held -= 1;
                    let reclaim = state.references.decrement();
                    state.check_reclaim(reclaim);
                })
            });

            {
                let mut state = allocation.lock().unwrap();
                state.owner_live = false;
                let reclaim = !state.references.retire();
                state.check_reclaim(reclaim);
            }
            for worker in workers {
                worker.join().unwrap();
            }
            assert!(allocation.lock().unwrap().reclaimed);
        });
    }
}
