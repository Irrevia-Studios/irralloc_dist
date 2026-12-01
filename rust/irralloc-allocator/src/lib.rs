//! Rust allocations through the hardened `libirralloc.so`.
//!
//! Select [`Irralloc`] with `#[global_allocator]` and link/load the shared library
//! at process startup. The application and its native libraries must use one
//! allocator per address space. One random routing identity covers every Rust
//! allocation; this crate adds no per-language-type instrumentation or interface.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(
    clippy::blanket_clippy_restriction_lints,
    clippy::implicit_return,
    clippy::semicolon_outside_block,
    reason = "All Clippy groups are enabled; expression returns and semicolons inside unsafe blocks retain ordinary Rust syntax."
)]
use core::{
    alloc::{GlobalAlloc, Layout},
    cmp,
    ffi::c_char,
    mem::{MaybeUninit, align_of, size_of},
    ptr,
};

#[cfg(not(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
)))]
compile_error!("irralloc-allocator requires x86-64 Linux LP64");

// ABI: The linked production DSO exports these exact version-1 C signatures;
// Descriptor's size and alignment are asserted below. Each call site documents
// its pointer, layout, lifetime, and ownership obligations.
#[link(name = "irralloc", kind = "dylib")]
unsafe extern "C" {
    fn irralloc_rust_v1_process_descriptor(out: *mut Descriptor) -> i32;
    fn __typed_alloc_v1_aligned_alloc(
        descriptor: *const Descriptor,
        alignment: usize,
        size: usize,
    ) -> *mut u8;
    fn __typed_alloc_v1_calloc(descriptor: *const Descriptor, count: usize, size: usize)
    -> *mut u8;
    fn __typed_alloc_v1_realloc(
        descriptor: *const Descriptor,
        pointer: *mut u8,
        size: usize,
    ) -> *mut u8;
    fn __typed_alloc_v1_free(descriptor: *const Descriptor, pointer: *mut u8);
    fn abort() -> !;
}

/// Successful result from the versioned native adapter bridge.
const SUCCESS: i32 = 0;

/// Attempt identity setup at startup; methods retry recoverable failure.
// LINK INVARIANT: The production DSO's verified init-array order places policy and
// allocator initialization at priorities 100 and 101 before this priority 102
// identity attempt; no allocator-owned pointer is published by the callback.
#[used]
#[unsafe(link_section = ".init_array.00102")]
static INITIALIZE: extern "C" fn() = initialize;

/// Private native descriptor copy; never exposed through the adapter API.
#[repr(C)]
struct Descriptor {
    /// Native descriptor format version.
    abi_version: u32,
    /// Identity-known and contains-pointer flags.
    flags: u32,
    /// Random process identity shared across all adapter allocations.
    identity: [u8; 32],
    /// Zero: this routing identity does not describe a single language type.
    object_size: u64,
    /// Zero: individual allocation layouts supply alignment.
    object_alignment: u64,
    /// Null: any canonical text remains owned by the DSO.
    canonical_type: *const c_char,
}
const _: () = assert!(
    size_of::<Descriptor>() == 64 && align_of::<Descriptor>() == 8,
    "Rust adapter descriptor must match the native version-1 ABI"
);

/// A stateless adapter to the process's startup-linked irralloc shared library.
#[expect(
    clippy::exhaustive_structs,
    reason = "The stateless unit allocator is constructed directly in global_allocator declarations."
)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Irralloc;

// SAFETY: The DSO serializes ownership and metadata access across threads. Each
// method forwards valid GlobalAlloc requests, preserves required alignment, and
// returns null on allocation failure. No method unwinds or allocates recursively.
unsafe impl GlobalAlloc for Irralloc {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some(identity) = process_descriptor() else {
            return ptr::null_mut();
        };
        // SAFETY: Layout supplies a valid nonzero size and power-of-two alignment;
        // irralloc's aligned API accepts sizes that are not alignment multiples.
        unsafe {
            __typed_alloc_v1_aligned_alloc(&raw const identity, layout.align(), layout.size())
        }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if layout.align() <= 16 {
            let Some(identity) = process_descriptor() else {
                return ptr::null_mut();
            };
            // SAFETY: The valid Layout extent is requested with the Rust routing identity;
            // the DSO's calloc zeroes the complete requested extent on success.
            return unsafe { __typed_alloc_v1_calloc(&raw const identity, 1, layout.size()) };
        }
        // SAFETY: The caller supplies a valid allocation layout.
        let result = unsafe { self.alloc(layout) };
        if !result.is_null() {
            // SAFETY: This fresh, exclusively owned allocation covers layout.size
            // bytes and has not escaped to the caller.
            unsafe {
                ptr::write_bytes(result, 0, layout.size());
            }
        }
        result
    }

    #[inline]
    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        let Some(identity) = process_descriptor() else {
            // SAFETY: a valid allocation implies successful permanent identity
            // initialization. Losing it violates the matching-DSO contract;
            // abort is non-returning and cannot unwind through GlobalAlloc.
            unsafe {
                abort();
            }
        };
        // SAFETY: GlobalAlloc requires the live base from this allocator, with no
        // subsequent access through the released allocation.
        unsafe {
            __typed_alloc_v1_free(&raw const identity, ptr);
        }
    }

    #[inline]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let Some(identity) = process_descriptor() else {
            return ptr::null_mut();
        };
        if layout.align() <= 16 {
            // SAFETY: GlobalAlloc supplies a live exclusive base and valid new
            // size. Native realloc preserves it on failure and aligns to >=16.
            return unsafe { __typed_alloc_v1_realloc(&raw const identity, ptr, new_size) };
        }
        // Native moving realloc need not preserve an alignment above 16.
        // Allocate the replacement before copying or releasing the original.
        // SAFETY: The GlobalAlloc caller guarantees valid new size/alignment.
        let replacement = unsafe {
            __typed_alloc_v1_aligned_alloc(&raw const identity, layout.align(), new_size)
        };
        if !replacement.is_null() {
            // SAFETY: Both exclusive live extents cover this minimum size, are
            // disjoint, and copying preserves even uninitialized payload bytes.
            unsafe {
                ptr::copy_nonoverlapping(ptr, replacement, cmp::min(layout.size(), new_size));
            }
            // SAFETY: The successful replacement now owns the copied contents;
            // the original base is released exactly once, after the copy.
            unsafe {
                __typed_alloc_v1_free(&raw const identity, ptr);
            }
        }
        replacement
    }
}

/// Obtain a copied process identity after successful interning.
fn process_descriptor() -> Option<Descriptor> {
    let mut descriptor = MaybeUninit::uninit();
    // SAFETY: the versioned DSO bridge initializes this exclusive aligned stack
    // descriptor on success, and retains no pointer into the adapter's stack.
    if unsafe { irralloc_rust_v1_process_descriptor(descriptor.as_mut_ptr()) } != SUCCESS {
        return None;
    }
    // SAFETY: success initialized every field of this ABI-matched descriptor.
    Some(unsafe { descriptor.assume_init() })
}

/// Attempt identity setup before ordinary application constructors.
#[expect(
    clippy::single_call_fn,
    reason = "The ELF init array needs a named extern C callback."
)]
extern "C" fn initialize() {
    // Resource failure is retried by allocation methods, returning null on
    // failure. No wrapper-local lock or recursive allocation is involved.
    let _initialized = process_descriptor();
}
