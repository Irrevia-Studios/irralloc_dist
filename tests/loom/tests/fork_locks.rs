//! Exercise the production atfork lock sequence against a competing owner.

#[path = "../../../src/fork_locks.rs"]
mod fork_locks;

mod lock {
    use loom::{
        sync::{Condvar, Mutex as Monitor},
        thread::{self, ThreadId},
    };
    use std::cell::RefCell;

    loom::thread_local! {
        static HELD: RefCell<Vec<u8>> = RefCell::new(Vec::new());
    }

    pub struct Mutex<T> {
        rank: u8,
        owner: Monitor<Option<ThreadId>>,
        wake: Condvar,
        value: T,
    }

    impl<T> Mutex<T> {
        pub fn new(rank: u8, value: T) -> Self {
            Self {
                rank,
                value,
                owner: Monitor::new(None),
                wake: Condvar::new(),
            }
        }

        pub fn is_held(&self) -> bool {
            self.owner.lock().unwrap().is_some()
        }

        pub unsafe fn raw(&self) -> *const T {
            assert_eq!(*self.owner.lock().unwrap(), Some(thread::current().id()));
            core::ptr::from_ref(&self.value)
        }

        pub unsafe fn release_fork(&self) {
            let mut owner = self.owner.lock().unwrap();
            assert_eq!(owner.take(), Some(thread::current().id()));
            HELD.with(|ranks| {
                let mut ranks = ranks.borrow_mut();
                let index = ranks.iter().position(|&rank| rank == self.rank).unwrap();
                ranks.remove(index);
            });
            self.wake.notify_one();
        }
    }

    pub unsafe fn hold<T>(gate: &Mutex<T>) {
        HELD.with(|ranks| assert!(ranks.borrow().iter().all(|&rank| rank < gate.rank)));
        let mut owner = gate.owner.lock().unwrap();
        while owner.is_some() {
            owner = gate.wake.wait(owner).unwrap();
        }
        *owner = Some(thread::current().id());
        HELD.with(|ranks| ranks.borrow_mut().push(gate.rank));
    }
}

mod state {
    use super::lock::Mutex;

    pub struct Domains([Mutex<()>; 2]);

    impl Domains {
        pub unsafe fn visit(&self, mut visit: impl FnMut(&Mutex<()>)) {
            for class in &self.0 {
                visit(class);
            }
        }
    }

    pub struct State {
        pub domains: Mutex<Domains>,
        pub samples: Mutex<()>,
        pub large: Mutex<()>,
        pub classes: [Mutex<()>; 2],
        pub interop: Mutex<()>,
        pub types: Mutex<()>,
    }

    impl State {
        pub fn new() -> Self {
            Self {
                domains: Mutex::new(0, Domains([Mutex::new(3, ()), Mutex::new(4, ())])),
                samples: Mutex::new(1, ()),
                large: Mutex::new(2, ()),
                classes: [Mutex::new(5, ()), Mutex::new(6, ())],
                interop: Mutex::new(7, ()),
                types: Mutex::new(8, ()),
            }
        }

        pub fn assert_released(&self) {
            // The test calls this after joining every worker.
            unsafe {
                super::lock::hold(&self.domains);
                (&*self.domains.raw()).visit(|class| assert!(!class.is_held()));
                self.domains.release_fork();
            }
            assert!(!self.samples.is_held());
            assert!(!self.large.is_held());
            assert!(self.classes.iter().all(|class| !class.is_held()));
            assert!(!self.interop.is_held());
            assert!(!self.types.is_held());
        }
    }
}

use loom::{sync::Arc, thread};

#[test]
fn prepare_and_parent_follow_the_owner_registry_pool_order() {
    let mut model = loom::model::Builder::new();
    model.preemption_bound = Some(2);
    model.check(|| {
        let state = Arc::new(state::State::new());
        let compete = Arc::clone(&state);
        let owner = thread::spawn(move || {
            // Model one allowance registration holding the owner, registry
            // and pool gates used by the production call chain.
            unsafe {
                lock::hold(&compete.classes[0]);
                lock::hold(&compete.interop);
                lock::hold(&compete.types);
                compete.types.release_fork();
                compete.interop.release_fork();
                compete.classes[0].release_fork();
            }
        });

        // The modeled prepare/parent pair spans the same owned gate set.
        unsafe {
            fork_locks::hold(&state);
            fork_locks::release_parent(&state);
        }
        owner.join().unwrap();
        state.assert_released();
    });
}
