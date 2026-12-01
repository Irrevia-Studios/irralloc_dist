//! Extra references and owner-operation state, serialized by allocation locks.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Admission checks the counter bound before increment; reference increments/decrements check overflow/underflow and preserve disjoint count/state bits."
)]
#![forbid(unsafe_code)]
#[path = "resize_admission.rs"]
mod admission;
use crate::{geometry as g, os};
use core::sync::atomic::{AtomicU32, Ordering};

#[repr(align(64))]
struct Gate(AtomicU32);
// Only moving resizes enter admission. Independent cache lines prevent callers
// using different arenas from writing one global counter on every realloc.
static FORK_GATE: Gate = Gate(AtomicU32::new(0));
static RESIZES: [Gate; g::ARENAS] = [const { Gate(AtomicU32::new(0)) }; g::ARENAS];

pub struct ResizeScope {
    arena: usize,
}
impl ResizeScope {
    /// Nonblocking admission while holding the old allocation's metadata lock.
    /// On refusal the caller releases that lock before waiting and revalidates.
    pub fn try_enter(arena: usize) -> Option<Self> {
        admission::try_enter(&FORK_GATE.0, &RESIZES[arena].0).then(|| Self { arena })
    }
}
impl Drop for ResizeScope {
    fn drop(&mut self) {
        admission::leave(&FORK_GATE.0, &RESIZES[self.arena].0);
    }
}
pub fn wait_for_admission() {
    admission::wait_open(&FORK_GATE.0);
}
pub fn before_fork() {
    // INIT serializes fork handlers. Drain admission before taking class locks:
    // movers need those locks to finish and clear the old allocation's busy bit.
    admission::close_and_drain(&FORK_GATE.0, RESIZES.iter().map(|gate| &gate.0));
}
pub fn after_fork() {
    admission::reopen(&FORK_GATE.0);
}
pub fn child_fork() {
    for gate in &RESIZES {
        gate.0.store(0, Ordering::Relaxed);
    }
    FORK_GATE.0.store(0, Ordering::SeqCst);
}

#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct References(u32);
impl References {
    pub const ZERO: Self = Self(0);
    const RETIRED: u32 = 1 << 31;
    const RESIZING: u32 = 1 << 30;
    const COMPILER: u32 = 1 << 29;
    const CLEARED: u32 = 1 << 28;
    const COUNT: u32 = Self::CLEARED - 1;
    pub const fn initial(compiler_managed: bool) -> Self {
        if compiler_managed {
            Self(Self::COMPILER | 1)
        } else {
            Self::ZERO
        }
    }
    pub const fn compiler_managed(self) -> bool {
        self.0 & Self::COMPILER != 0
    }
    pub const fn retired(self) -> bool {
        self.0 & Self::RETIRED != 0
    }
    pub const fn cleared(self) -> bool {
        self.0 & Self::CLEARED != 0
    }
    pub const fn resizing(self) -> bool {
        self.0 & Self::RESIZING != 0
    }
    pub fn mark_cleared(&mut self) {
        if !self.retired() {
            os::fatal("clearing a non-retired allocation");
        }
        self.0 |= Self::CLEARED;
    }
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
    pub const fn bits(self) -> u32 {
        self.0
    }
    pub const fn count(self) -> u32 {
        self.0 & Self::COUNT
    }
    pub const fn has_extra(self) -> bool {
        self.count() > if self.compiler_managed() { 1 } else { 0 }
    }
    pub fn check_owned(self) {
        if self.0 & Self::RETIRED != 0 {
            os::fatal("retired allocation");
        }
        if self.0 & Self::RESIZING != 0 {
            os::fatal("allocation is being resized");
        }
    }
    pub fn increment(&mut self) {
        if self.count() == Self::COUNT {
            os::fatal("reference count overflow");
        }
        // A retired allocation remains registered only while references exist.
        if self.0 & Self::RETIRED != 0 && self.count() == 0 {
            os::fatal("reference to reclaimed allocation");
        }
        self.0 += 1;
    }
    pub fn decrement(&mut self) -> bool {
        if self.count() == 0 {
            if crate::config::WARNINGS_ARE_ERRORS {
                os::fatal("reference count underflow; potential memory leak");
            }
            os::diagnostic(b"[irralloc] warning: unmatched reference decrement; potential memory leak; allocation retained\n");
            return false;
        }
        self.0 -= 1;
        self.0 & (Self::RETIRED | Self::COMPILER) != 0 && self.count() == 0
    }
    pub fn retire(&mut self) -> bool {
        self.check_owned();
        // No count update is needed for an owner with no extra references.
        // Slabs may still represent this baseline without a count array.
        if !self.has_extra() {
            return false;
        }
        if self.compiler_managed() {
            return !self.decrement();
        }
        if self.count() == 0 {
            false
        } else {
            self.0 |= Self::RETIRED;
            true
        }
    }
    pub fn begin_resize(&mut self) {
        self.check_owned();
        self.0 |= Self::RESIZING;
    }
    pub fn end_resize(&mut self) {
        if self.0 & Self::RESIZING == 0 || self.0 & Self::RETIRED != 0 {
            os::fatal("invalid resize state");
        }
        self.0 &= !Self::RESIZING;
    }
}
