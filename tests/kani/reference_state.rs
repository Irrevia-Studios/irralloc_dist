//! Verify the packed reference state with
//! `RUSTFLAGS=--edition=2024 kani --solver kissat tests/kani/reference_state.rs`.

#[allow(
    dead_code,
    reason = "This harness checks reference state without running the fork gate."
)]
#[path = "../../src/references.rs"]
mod references;

mod config {
    pub const WARNINGS_ARE_ERRORS: bool = false;
}

mod geometry {
    pub const ARENAS: usize = 1;
}

mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }

    pub fn diagnostic(_: &[u8]) {}
}

#[allow(
    dead_code,
    reason = "Fork gate entry points compile against the model boundary."
)]
mod futex {
    use core::sync::atomic::AtomicU32;

    pub fn wait(_: &AtomicU32, _: u32) {
        unreachable!("reference state does not wait on a futex");
    }

    pub fn wake(_: &AtomicU32, _: u32) {
        unreachable!("reference state does not wake a futex");
    }
}

use references::References;

const COUNT_MASK: u32 = (1 << 28) - 1;

#[kani::proof]
fn increment_preserves_the_packed_flags() {
    let bits: u32 = kani::any();
    let mut state = References::from_bits(bits);
    let count = bits & COUNT_MASK;
    kani::assume(count < COUNT_MASK && (!state.retired() || count != 0));

    state.increment();

    assert_eq!(state.count(), count + 1);
    assert_eq!(state.bits() & !COUNT_MASK, bits & !COUNT_MASK);
}

#[kani::proof]
fn decrement_preserves_flags_and_reports_final_release() {
    let bits: u32 = kani::any();
    let original = References::from_bits(bits);
    let mut state = original;
    let count = bits & COUNT_MASK;

    let released = state.decrement();

    assert_eq!(state.count(), count.saturating_sub(1));
    assert_eq!(state.bits() & !COUNT_MASK, bits & !COUNT_MASK);
    assert_eq!(
        released,
        count == 1 && (original.retired() || original.compiler_managed())
    );
}

#[kani::proof]
fn owner_retirement_preserves_the_reference_model() {
    let compiler_managed: bool = kani::any();
    let count: u32 = kani::any();
    let owner_count = u32::from(compiler_managed);
    kani::assume((owner_count..=COUNT_MASK).contains(&count));
    let flags = References::initial(compiler_managed).bits() & !COUNT_MASK;
    let mut state = References::from_bits(flags | count);

    let retained = state.retire();

    let extra = count > owner_count;
    assert_eq!(retained, extra);
    assert_eq!(state.compiler_managed(), compiler_managed);
    assert_eq!(state.retired(), extra && !compiler_managed);
    assert!(!state.cleared() && !state.resizing());
    assert_eq!(state.count(), count - u32::from(extra && compiler_managed));
}

#[kani::proof]
fn resize_round_trip_preserves_the_packed_state() {
    let bits: u32 = kani::any();
    let mut state = References::from_bits(bits);
    kani::assume(!state.retired() && !state.resizing() && !state.cleared());

    state.begin_resize();
    assert!(state.resizing());
    assert_eq!(state.count(), bits & COUNT_MASK);
    state.end_resize();

    assert_eq!(state.bits(), bits);
}

#[kani::proof]
fn destructive_retirement_marks_only_the_cleared_flag() {
    let bits: u32 = kani::any();
    let original = References::from_bits(bits);
    kani::assume(original.retired() && !original.resizing());

    let mut state = original;
    state.mark_cleared();
    assert!(state.cleared());
    assert_eq!(
        state.bits() ^ original.bits(),
        if original.cleared() { 0 } else { 1 << 28 }
    );
    state.mark_cleared();
    assert!(state.cleared());
    assert_eq!(state.count(), original.count());
}

#[kani::proof]
fn ending_resize_preserves_reference_changes_during_resize() {
    let managed: bool = kani::any();
    let initial = References::initial(managed);
    let count: u32 = kani::any();
    let increment: bool = kani::any();
    kani::assume((u32::from(managed)..COUNT_MASK).contains(&count));
    let mut state = References::from_bits((initial.bits() & !COUNT_MASK) | count);
    let mut expected = state;

    state.begin_resize();
    if increment {
        state.increment();
        expected.increment();
    } else {
        assert_eq!(state.decrement(), expected.decrement());
    }
    assert!(state.resizing());
    state.end_resize();
    assert_eq!(state.bits(), expected.bits());
}
