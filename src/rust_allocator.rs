//! One routing identity for the process's Rust `GlobalAlloc` adapter.
use crate::{os, state, types};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub struct Identity {
    // Permanent record shared by every adapter allocation and thread.
    handle: AtomicUsize,
    ready: AtomicBool,
}

pub fn descriptor() -> Option<types::Descriptor> {
    let s = state::get();
    let _access = os::Access::open();
    let identity = &s.rust_identity;
    if !identity.ready.load(Ordering::Acquire) {
        // Existing fork prepare/reset already serializes this mutex. There is
        // no wrapper-local once gate to strand when another thread forks.
        let mut domains = s.domains.lock();
        if !identity.ready.load(Ordering::Relaxed) {
            let mut handle = identity.handle.load(Ordering::Relaxed);
            if handle == 0 {
                let mut descriptor = types::unknown();
                descriptor.flags = 1;
                domains.rng.bytes(&mut descriptor.identity);
                descriptor.canonical_type = c"Rust process allocator".as_ptr();
                // SAFETY: the local descriptor and static text are readable;
                // metadata is open, with domains-before-pool lock ordering.
                handle = unsafe { types::intern(s, &raw const descriptor, 1) }?;
                identity.handle.store(handle, Ordering::Relaxed);
            }
            identity.ready.store(true, Ordering::Release);
        }
    }
    // SAFETY: Acquire publication follows permanent record interning;
    // metadata access stays open while copying the immutable scalar descriptor.
    let mut descriptor = unsafe { types::descriptor(identity.handle.load(Ordering::Relaxed)) };
    // Expose no metadata/text pointer to the adapter. First-interned text is
    // retained internally; subsequent matching descriptors need no text field.
    descriptor.canonical_type = core::ptr::null();
    Some(descriptor)
}
