//! Deliberate UB canaries: the driver requires interpreter rejection.
#![allow(
    clippy::blanket_clippy_restriction_lints,
    clippy::implicit_return,
    clippy::allow_attributes,
    clippy::absolute_paths,
    clippy::arbitrary_source_item_ordering,
    clippy::unseparated_literal_suffix,
    clippy::missing_docs_in_private_items,
    clippy::missing_assert_message,
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::unwrap_used,
    clippy::panic,
    clippy::multiple_unsafe_ops_per_block,
    clippy::undocumented_unsafe_blocks,
    reason = "Isolated deliberately invalid checker canaries use ordinary test control flow and must be rejected; the unsafe blocks intentionally violate safety contracts, not pretend to satisfy them."
)]
use std::{
    alloc::{Layout, alloc, dealloc},
    sync::{
        Arc, Barrier,
        atomic::{AtomicPtr, Ordering},
    },
};
fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("use-after-free") => {
            let layout = Layout::new::<u8>();
            // Deliberate UB in this isolated checker canary, never production code.
            unsafe {
                let pointer = alloc(layout);
                assert!(!pointer.is_null());
                pointer.write(1);
                dealloc(pointer, layout);
                std::hint::black_box(pointer.read());
            }
        }
        Some("alias") => {
            let mut value = 0u8;
            let pointer = &raw mut value;
            // Deliberate conflicting mutable borrows, rejected by both models.
            unsafe {
                let reference = &mut *pointer;
                *reference = 1;
                pointer.write(2);
                std::hint::black_box(*reference);
            }
        }
        Some("data-race") => {
            let pointer = Box::into_raw(Box::new(0u8));
            let shared = Arc::new(AtomicPtr::new(pointer));
            let start = Arc::new(Barrier::new(2));
            let mut workers = Vec::new();
            for _ in 0usize..2 {
                let worker_shared = Arc::clone(&shared);
                let worker_start = Arc::clone(&start);
                workers.push(std::thread::spawn(move || {
                    let worker_pointer = worker_shared.load(Ordering::Relaxed);
                    // Both workers must exist before either write. Their writes
                    // remain unordered after this rendezvous.
                    worker_start.wait();
                    // Deliberate unordered non-atomic writes in a checker canary.
                    unsafe {
                        worker_pointer.write(1);
                    }
                }));
            }
            for worker in workers {
                worker.join().unwrap();
            }
            // SAFETY: both threads have joined; this is the unique owning pointer.
            unsafe {
                drop(Box::from_raw(pointer));
            }
        }
        _ => panic!("choose use-after-free, alias or data-race"),
    }
}
