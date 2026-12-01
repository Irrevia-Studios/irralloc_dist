//! Allocator gate acquisition and release for the atfork parent callbacks.
use crate::{lock, state::State};

/// # Safety
/// Initialization and resize admission are closed and the matching parent or
/// child callback will release or reset these gates. Metadata access is open.
pub unsafe fn hold(s: &State) {
    // SAFETY: the caller guarantees paired callbacks and metadata access.
    // Lock the permanent domain registry before visiting its initialized
    // classes. No guard or reference crosses the prepare callback.
    unsafe {
        lock::hold(&s.domains);
        lock::hold(&s.samples);
        lock::hold(&s.large);
        (&*s.domains.raw()).visit(|class| lock::hold(class));
        for class in &s.classes {
            lock::hold(class);
        }
        lock::hold(&s.interop);
        lock::hold(&s.types);
    }
}

/// # Safety
/// The matching prepare callback owns each gate and left no value reference
/// alive. Metadata access is open and resize admission is still closed.
pub unsafe fn release_parent(s: &State) {
    // SAFETY: the paired prepare owns these gates. Keep the registry gate
    // held while visiting its stable list of initialized classes.
    unsafe {
        s.types.release_fork();
        s.interop.release_fork();
        for class in s.classes.iter().rev() {
            class.release_fork();
        }
        s.large.release_fork();
        (&*s.domains.raw()).visit(|class| class.release_fork());
        s.samples.release_fork();
        s.domains.release_fork();
    }
}
