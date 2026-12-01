//! Verify the checked padding extent with arbitrary initialized bytes.
#![deny(unsafe_op_in_unsafe_fn)]

#[path = "../../src/memory.rs"]
mod memory;
#[path = "../../src/padding.rs"]
mod padding;

mod types {
    use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

    pub static CHECK: AtomicBool = AtomicBool::new(false);

    pub unsafe fn padding_check_required(_: usize) -> bool {
        CHECK.load(Relaxed)
    }
}

mod os {
    use core::{
        ptr,
        sync::atomic::{AtomicBool, AtomicPtr, Ordering::Relaxed},
    };

    pub const PAYLOAD_BYTES: usize = 8;
    pub const BASE: usize = 8;
    pub static PAYLOAD: AtomicPtr<u8> = AtomicPtr::new(ptr::null_mut());
    pub static REJECT: AtomicBool = AtomicBool::new(false);

    pub fn ptr(address: usize) -> *mut u8 {
        assert!((BASE..BASE + PAYLOAD_BYTES).contains(&address));
        let payload = PAYLOAD.load(Relaxed);
        assert!(!payload.is_null());
        // SAFETY: the harness retains the sole original buffer for this
        // offset and for the entire subsequent read.
        unsafe { payload.add(address - BASE) }
    }

    pub fn fatal(_: &str) -> ! {
        assert!(REJECT.load(Relaxed));
        kani::assume(false);
        unreachable!()
    }
}

#[kani::proof]
#[kani::unwind(10)]
fn padding_uses_only_the_checked_tail_of_the_live_buffer() {
    use core::sync::atomic::Ordering::Relaxed;
    let mut bytes: [u8; os::PAYLOAD_BYTES] = kani::any();
    let extent = usize::from(kani::any::<u8>());
    let capacity = usize::from(kani::any::<u8>());
    let check: bool = kani::any();
    kani::assume(extent <= bytes.len() && capacity <= bytes.len());

    let nonzero_tail = bytes
        .iter()
        .enumerate()
        .fold(false, |found, (index, &byte)| {
            found | (index >= extent && index < capacity && byte != 0)
        });
    let valid = extent <= capacity && (!check || !nonzero_tail);
    os::PAYLOAD.store(bytes.as_mut_ptr(), Relaxed);
    os::REJECT.store(!valid, Relaxed);
    types::CHECK.store(check, Relaxed);

    // SAFETY: capacity is within this initialized, exclusively held buffer.
    // An inverted extent exercises the production precondition check, which
    // must stop before pointer construction.
    unsafe { padding::check(os::BASE, extent, capacity, 1) };
    assert!(valid);
}
