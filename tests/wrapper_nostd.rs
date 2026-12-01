#![no_std]
//! A no_std downstream crate can name and use the adapter through core alone.
use core::alloc::{GlobalAlloc as _, Layout};
use irralloc_allocator::Irralloc;

/// # Safety
/// The returned pointer is either null or a fresh 37-byte allocation to release
/// through the same allocator after the caller finishes using it.
pub unsafe fn allocate() -> *mut u8 {
    // SAFETY: Both scalar geometry values form a valid nonzero Layout.
    let layout = Layout::from_size_align(37, 64).expect("constant layout");
    // SAFETY: The valid nonzero allocation request transfers fresh ownership to
    // the caller and uses the startup-linked shared library.
    unsafe { Irralloc.alloc(layout) }
}
