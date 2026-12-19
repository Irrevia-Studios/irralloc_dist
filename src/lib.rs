#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Validated allocation geometry bounds offset subtraction and statistics; copies use checked extents/overlap and request multiplication is checked or saturated to a rejected sentinel."
)]
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(
    clippy::blanket_clippy_restriction_lints,
    clippy::implicit_return,
    clippy::question_mark_used,
    reason = "Maximum lint coverage retains idiomatic expression/Option control flow."
)]
#![allow(
    clippy::allow_attributes,
    reason = "Configuration-dependent exceptions cannot use expect: some profiles do not trigger them."
)]
#![allow(
    clippy::absolute_paths,
    clippy::arbitrary_source_item_ordering,
    clippy::decimal_literal_representation,
    clippy::default_numeric_fallback,
    clippy::else_if_without_else,
    clippy::impl_trait_in_params,
    clippy::min_ident_chars,
    clippy::missing_docs_in_private_items,
    clippy::partial_pub_fields,
    clippy::pub_use,
    clippy::semicolon_inside_block,
    clippy::semicolon_outside_block,
    clippy::shadow_reuse,
    clippy::shadow_same,
    clippy::shadow_unrelated,
    clippy::single_call_fn,
    clippy::single_char_lifetime_names,
    clippy::unseparated_literal_suffix,
    reason = "Internal C-ABI allocator code uses local visibility, named module boundaries, decimal byte budgets and ordinary Rust syntax; mutually opposed style rules do not govern safety."
)]
#![allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "Related mapping/initialization operations share the individually documented extent and lock proof; splitting each pointer expression adds no distinct safety boundary."
)]
#![cfg_attr(
    not(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    )),
    allow(dead_code)
)]
#[cfg(not(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
)))]
compile_error!("irralloc requires x86-64 Linux LP64");
#[cfg(all(not(test), not(panic = "abort")))]
compile_error!("irralloc production builds require panic=abort");
mod access_policy;
mod bootstrap;
mod canary;
mod canary_cache;
mod config;
mod division;
mod fork_locks;
mod free_policy;
mod futex;
mod geometry;
mod interop;
mod isolation;
mod large;
mod link_encoding;
mod lock;
mod memory;
mod moving_resize;
mod os;
mod padding;
mod random;
mod references;
mod runtime;
mod rust_allocator;
mod sampling;
mod slab;
mod slot_bitmap;
mod state;
mod types;
use core::ffi::{c_int, c_void};
use geometry as g;
pub use types::Descriptor;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    os::fatal("Rust allocator invariant failure")
}
// Precompiled core can retain EH metadata even with panic=abort. Unwinding into
// this no_std allocator is unsupported; an unexpected personality call aborts.
#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() -> ! {
    os::fatal("unwinding into Rust allocator")
}
fn record_allocation_failure() {
    os::set_errno(os::ENOMEM);
    if os::failure_reason() == 0 {
        os::allocation_failure(1);
    }
}
fn failed() -> *mut c_void {
    record_allocation_failure();
    core::ptr::null_mut()
}
/// Route one allocation request to sampled, slab, isolated, or large storage.
///
/// # Safety
/// Metadata access must be open in initialized `s`. `handle` must be zero or a
/// permanent interned record, and `alignment` must be a nonzero power of two.
/// The caller takes ownership of any returned exact base.
unsafe fn allocate(s: &state::State, n: usize, alignment: usize, handle: usize) -> Option<usize> {
    let size = g::adjusted(n)?;
    let class = if alignment <= os::PAGE {
        if alignment > 16 {
            g::aligned_class(size, alignment)
        } else {
            g::small_class(size)
        }
    } else {
        None
    };
    if let Some(class) = class {
        // SAFETY: Metadata access is open and handle is a validated permanent interned record;
        // routing takes each owning mutex, and new mapping/slot geometry is checked
        // before publication.
        let domain = unsafe { types::allocation_domain(handle) };
        if domain > 1 {
            // SAFETY: Metadata access is open and handle is a validated permanent interned
            // record; routing takes each owning mutex, and new mapping/slot geometry is
            // checked before publication.
            let isolated = unsafe { s.domains.lock().class(s, domain, class) }?;
            // SAFETY: Metadata access is open and handle is a validated permanent interned
            // record; routing takes each owning mutex, and new mapping/slot geometry is
            // checked before publication.
            return unsafe { isolated.lock().allocate(s, handle, n) };
        }
        // Per-type bins retain permanent slab ownership within every arena.
        // Thread sharding avoids funneling a shared type identity (including
        // Rust's process identity) through one class mutex. Explicit private
        // domains returned above keep their separately selected classes.
        let arena = state::arena();
        let owner = &s.classes[arena * g::CLASSES + class];
        let mut slots = owner.lock();
        let forced = runtime::force_guard();
        let sample = class != 0
            && g::SIZES[class] <= os::PAGE
            && (forced
                || (config::GUARDED_SAMPLE_RATE != 0
                    && config::GUARDED_SLOTS != 0
                    && slots.rng.uniform(config::GUARDED_SAMPLE_RATE) == 0));
        if !sample {
            // SAFETY: Metadata access is open and handle is a validated permanent interned
            // record; routing takes each owning mutex, and new mapping/slot geometry is
            // checked before publication.
            return unsafe { slots.allocate(s, handle, n) };
        }
        // Do not serialize ordinary allocations on the sampling mutex, or hold
        // a class lock while taking it (fork takes sampling before classes).
        drop(slots);
        if forced {
            runtime::guard_attempt();
        }
        // SAFETY: Metadata access is open and handle is a validated permanent interned record;
        // routing takes each owning mutex, and new mapping/slot geometry is checked
        // before publication.
        if let Some(p) = unsafe { s.samples.lock().allocate(class, alignment, handle, n) } {
            return Some(p);
        }
        if forced {
            runtime::guard_fallback();
        }
        // SAFETY: Metadata access is open and handle is a validated permanent interned record;
        // routing takes each owning mutex, and new mapping/slot geometry is checked
        // before publication.
        unsafe { owner.lock().allocate(s, handle, n) }
    } else {
        // SAFETY: Metadata access is open and handle is a validated permanent interned record;
        // routing takes each owning mutex, and new mapping/slot geometry is checked
        // before publication.
        unsafe {
            types::allocation_domain(handle);
        }
        // SAFETY: Metadata access is open and handle is a validated permanent interned record;
        // routing takes each owning mutex, and new mapping/slot geometry is checked
        // before publication.
        unsafe {
            s.large
                .lock()
                .allocate(g::large_size(size)?, alignment, handle, n)
        }
    }
}
/// # Safety
/// descriptor must be NULL or readable descriptor/text for this call.
/// ORDINARY selects the fixed malloc caller contract; successful storage is owned.
unsafe fn allocation<const ORDINARY: bool>(
    n: usize,
    alignment: usize,
    descriptor: *const Descriptor,
    version: u32,
) -> *mut c_void {
    let saved = os::errno();
    os::allocation_failure(0);
    // SAFETY: The readable descriptor/text contract is forwarded to allocation_inner, which
    // checks request/alignment and initializes new owned storage.
    let result = unsafe { allocation_inner::<ORDINARY>(n, alignment, descriptor, version) };
    if !result.is_null() {
        os::set_errno(saved);
    }
    result
}
/// # Safety
/// descriptor must be NULL or readable descriptor/text for this call.
/// ORDINARY supplies malloc defaults; all allocation metadata is locked before use.
unsafe fn allocation_inner<const ORDINARY: bool>(
    n: usize,
    alignment: usize,
    descriptor: *const Descriptor,
    version: u32,
) -> *mut c_void {
    // Specialize only absent C caller arguments. Placement and allocation
    // validation remain in the shared implementation.
    let (alignment, descriptor, version) = if ORDINARY {
        (16, core::ptr::null(), 0)
    } else {
        (alignment, descriptor, version)
    };
    if alignment == 0 || !alignment.is_power_of_two() {
        os::set_errno(os::EINVAL);
        return core::ptr::null_mut();
    }
    if g::adjusted(n).is_none() {
        return failed();
    }
    let s = state::get();
    let _access = os::Access::open();
    // SAFETY: The ABI caller supplies readable Descriptor/text or NULL; intern bounds text and
    // initializes a committed permanent record under the pool lock before returning its
    // handle.
    let Some(handle) = (unsafe { types::intern(s, descriptor, version) }) else {
        return failed();
    };
    // SAFETY: The ABI caller supplies readable descriptor/text or NULL; metadata access is open,
    // intern validates/copies it under the pool lock, and allocation routes under each
    // owner mutex.
    unsafe { allocate(s, n, alignment, handle) }.map_or_else(failed, |p| os::ptr(p).cast())
}
fn require_state() -> &'static state::State {
    state::existing().unwrap_or_else(|| os::fatal("invalid uninitialized allocator usage"))
}
fn object_class(
    s: &'static state::State,
    address: usize,
) -> Option<&'static crate::lock::Mutex<slab::Class>> {
    slab::owner(s, address).map_or_else(
        || isolation::owner(s, address),
        |owner| Some(&s.classes[owner]),
    )
}
#[allow(
    clippy::single_option_map,
    reason = "The shared validator accepts the optional sized-deallocation contract directly."
)]
fn expected_small(size: Option<usize>, alignment: Option<usize>) -> Option<usize> {
    size.map(|n| {
        let n = g::adjusted(n).unwrap_or_else(|| os::fatal("sized deallocation mismatch (small)"));
        let class = alignment.map_or_else(
            || g::small_class(n),
            |a| {
                if a == 0 || !a.is_power_of_two() || a > os::PAGE {
                    os::fatal("invalid sized deallocation alignment (small)");
                }
                if a > 16 {
                    g::aligned_class(n, a)
                } else {
                    g::small_class(n)
                }
            },
        );
        g::SIZES[class.unwrap_or_else(|| os::fatal("sized deallocation mismatch (small)"))]
    })
}
fn check_small_alignment(address: usize, size: usize, alignment: Option<usize>) {
    if alignment
        .is_some_and(|a| a > os::PAGE || !size.is_multiple_of(a) || !address.is_multiple_of(a))
    {
        os::fatal("aligned deallocation mismatch (small)");
    }
}
/// Return remaining usable bytes and the original type record for held storage.
///
/// # Safety
/// Metadata access must be open in initialized `s`. `address` must be retained
/// by an owner or counted reference and must be an exact base unless `interior`
/// permits a usable small/sampled interior. Large inputs are exact bases.
unsafe fn details(s: &'static state::State, address: usize, interior: bool) -> (usize, usize) {
    if let Some(class) = object_class(s, address) {
        // SAFETY: Metadata access is open; the selected allocation mutex validates membership,
        // live/nonquarantined state and canary. Registered reference-held retirement
        // remains readable without permitting owner mutation.
        let object = unsafe { class.lock().locate_query(address, interior) };
        (
            object.requested - (address - object.base),
            object.type_handle,
        )
    } else {
        let mut samples = s.samples.lock();
        if samples.contains(address) {
            // SAFETY: Metadata access is open; the selected allocation mutex validates
            // membership, live/nonquarantined state and canary. Registered reference-held
            // retirement remains readable without permitting owner mutation.
            let object = unsafe { samples.lookup_query(address, interior) };
            return (
                object.requested - (address - object.user),
                object.type_handle,
            );
        }
        drop(samples);
        // SAFETY: Metadata access is open; the selected allocation mutex validates membership,
        // live/nonquarantined state and canary. Registered reference-held retirement
        // remains readable without permitting owner mutation.
        let large = unsafe { s.large.lock().lookup_reference(address) };
        (large.requested, large.type_handle)
    }
}
/// # Safety
/// Metadata access must be open. address must be an exclusively owned exact
/// allocation base in s. Optional expectations follow the original allocation API.
/// ORDINARY removes only absent size/alignment expectations, preserving stored type.
unsafe fn release<const ORDINARY: bool>(
    s: &'static state::State,
    address: usize,
    expected: Option<types::Expected>,
    size: Option<usize>,
    alignment: Option<usize>,
) {
    let (size, alignment) = if ORDINARY {
        (None, None)
    } else {
        (size, alignment)
    };
    if let Some(owner) = object_class(s, address) {
        let mut class = owner.lock();
        // SAFETY: Metadata access is open and the allocation mutex validates the exact
        // owner/canary/type/size/alignment before retirement; only zero-reference final
        // ownership can reclaim storage.
        let object = unsafe { class.locate(address, false) };
        check_small_alignment(address, class.size, alignment);
        let expected_size = expected_small(size, alignment);
        // SAFETY: Metadata access is open and the allocation mutex validates the exact
        // owner/canary/type/size/alignment before retirement; only zero-reference final
        // ownership can reclaim storage.
        unsafe {
            class.free(object, expected, expected_size);
        }
    } else {
        let mut samples = s.samples.lock();
        if samples.contains(address) {
            if alignment.is_some() {
                // SAFETY: Metadata access is open and the allocation mutex validates the exact
                // owner/canary/type/size/alignment before retirement; only zero-reference
                // final ownership can reclaim storage.
                let object = unsafe { samples.lookup(address, false) };
                check_small_alignment(address, g::SIZES[object.class], alignment);
            }
            // SAFETY: Metadata access is open and the allocation mutex validates the exact
            // owner/canary/type/size/alignment before retirement; only zero-reference
            // final ownership can reclaim storage.
            unsafe {
                samples.free(address, expected, expected_small(size, alignment));
            }
            return;
        }
        drop(samples);
        let adjusted = size.map(|n| {
            g::adjusted(n).unwrap_or_else(|| os::fatal("sized deallocation mismatch (large)"))
        });
        let mut large = s.large.lock();
        if let Some(alignment) = alignment {
            // SAFETY: Metadata access is open and the allocation mutex validates the exact
            // owner/canary/type/size/alignment before retirement; only zero-reference
            // final ownership can reclaim storage.
            let region = unsafe { large.lookup(address) };
            if alignment.max(os::PAGE) != region.alignment {
                os::fatal("aligned deallocation mismatch (large)");
            }
        }
        // SAFETY: Metadata access is open and the allocation mutex validates the exact
        // owner/canary/type/size/alignment before retirement; only zero-reference final
        // ownership can reclaim storage.
        unsafe {
            large.free(address, expected, adjusted);
        }
    }
}
/// Complete a moving resize on its old allocation.
///
/// # Safety
/// Metadata access must be open and the same live resize admission that marked
/// `address` busy must remain held. `address` is the exact old base; `retire`
/// transfers final owner authority after the busy state is cleared.
unsafe fn finish_resize(s: &'static state::State, address: usize, retire: bool) {
    if let Some(owner) = object_class(s, address) {
        // SAFETY: This admitted mover retains its pinned busy allocation; metadata access and its
        // owning mutex serialize clearing busy and retirement with reference changes.
        unsafe { owner.lock().finish_resize(address, retire) };
    } else {
        let mut samples = s.samples.lock();
        if samples.contains(address) {
            // SAFETY: This admitted mover retains its pinned busy allocation; metadata access and
            // its owning mutex serialize clearing busy and retirement with reference
            // changes.
            unsafe { samples.finish_resize(address, retire) };
            return;
        }
        drop(samples);
        // SAFETY: This admitted mover retains its pinned busy allocation; metadata access and its
        // owning mutex serialize clearing busy and retirement with reference changes.
        unsafe { s.large.lock().finish_resize(address, retire) };
    }
}
/// Apply one reference-count operation to managed storage when present.
///
/// # Safety
/// A non-null managed `p` must be retained by an owner or existing count for
/// increment; decrement requires ownership of the count being released. For a
/// managed input, `descriptor` must remain readable for this call. Foreign and
/// null pointers are not dereferenced and remain no-ops.
unsafe fn reference_impl(
    p: *mut c_void,
    descriptor: *const Descriptor,
    version: u32,
    increment: bool,
) {
    if p.is_null() {
        return;
    }
    let saved = os::errno();
    let Some(s) = state::existing() else {
        return;
    };
    let _access = os::Access::open();
    let address = p.expose_provenance();
    if let Some(owner) = object_class(s, address) {
        // SAFETY: allocator-region ownership was established before reading the
        // caller's readable descriptor. The class validates allocation lifetime.
        let expected = unsafe { reference_expected(descriptor, version) };
        // SAFETY: The ABI caller retains the owner or counted reference and supplies readable
        // descriptor storage. Metadata access is open; the containing allocation,
        // usable interior and type/version are checked under its class mutex.
        unsafe { owner.lock().reference(s, address, expected, increment) };
    } else {
        let mut samples = s.samples.lock();
        if samples.contains(address) {
            // SAFETY: sampled-region ownership precedes descriptor inspection.
            let expected = unsafe { reference_expected(descriptor, version) };
            // SAFETY: The ABI caller retains the owner or counted reference and supplies readable
            // descriptor storage. Metadata access is open; the sampled allocation,
            // usable interior and type/version are checked under its mutex.
            unsafe { samples.reference(address, expected, increment) };
        } else {
            drop(samples);
            let mut large = s.large.lock();
            // SAFETY: the locked table compares addresses only; foreign storage
            // and descriptors remain untouched when no registered region contains it.
            let Some(base) = (unsafe { large.containing(address) }) else {
                os::set_errno(saved);
                return;
            };
            // SAFETY: the region is registered under this lock; the caller
            // supplies a readable descriptor for managed reference operations.
            let expected = unsafe { reference_expected(descriptor, version) };
            // SAFETY: The ABI caller retains the owner or counted reference and supplies readable
            // descriptor storage. containing resolved the retained logical extent
            // under this lock; the base and type/version are validated below.
            unsafe {
                if base == address {
                    large.reference(address, expected, increment);
                } else {
                    large.reference_at(base, address, expected, increment);
                }
            }
        }
    }
    os::set_errno(saved);
}
/// # Safety
/// For managed p, its containing allocation's owner or a counted reference must
/// remain valid throughout this call. Bases and usable interiors are accepted;
/// zero-size storage accepts its base only. Stale pointers cannot acquire a lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_refcount_inc(p: *mut c_void) {
    // SAFETY: The caller holds the owner or an existing counted reference throughout; NULL
    // descriptor selects the generic entry. The helper resolves and validates the
    // containing allocation before updating its count.
    unsafe { reference_impl(p, core::ptr::null(), 0, true) };
}
/// # Safety
/// For managed p, the caller owns a counted reference to its containing allocation.
/// Bases and usable interiors are accepted; zero-size storage accepts its base only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_refcount_dec(p: *mut c_void) {
    // SAFETY: The caller owns the counted reference being released; the helper validates its
    // containing allocation under its mutex. NULL and unmanaged inputs are no-ops.
    unsafe { reference_impl(p, core::ptr::null(), 0, false) };
}
/// # Safety
/// Same reference contract as the generic increment; d follows typed malloc.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_refcount_inc(d: *const Descriptor, p: *mut c_void) {
    // SAFETY: The caller supplies a readable descriptor and holds the owner or an existing
    // reference; the helper resolves the containing allocation and checks type/version.
    unsafe { reference_impl(p, d, 1, true) };
}
/// # Safety
/// Caller owns a counted reference to p; d follows typed malloc.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_refcount_dec(d: *const Descriptor, p: *mut c_void) {
    // SAFETY: The caller supplies a readable descriptor and owns the extra reference; the helper
    // validates type/version/base before final reclamation.
    unsafe { reference_impl(p, d, 1, false) };
}
/// # Safety
/// p must be NULL or an exclusively owned exact allocation base; descriptor
/// must be NULL or readable descriptor/text. Supplied size/alignment follow the
/// allocation contract. ORDINARY selects the generic free caller contract.
unsafe fn free_impl<const ORDINARY: bool>(
    p: *mut c_void,
    descriptor: *const Descriptor,
    size: Option<usize>,
    alignment: Option<usize>,
    version: u32,
) {
    // Generic free lacks caller expectations; the located allocation still
    // supplies its real type, reference model and resize/lifetime state.
    let (descriptor, size, alignment, version) = if ORDINARY {
        (core::ptr::null(), None, None, 0)
    } else {
        (descriptor, size, alignment, version)
    };
    if p.is_null() {
        return;
    }
    if alignment.is_some_and(|a| !a.is_power_of_two()) {
        os::fatal("invalid sized deallocation alignment");
    }
    let saved = os::errno();
    let s = require_state();
    let _access = os::Access::open();
    // SAFETY: The ABI caller supplies readable Descriptor storage or NULL; identity validates its
    // copied layout and does not retain the caller pointer.
    let identity = unsafe { types::identity(descriptor) };
    let strict = free_policy::strict(free_policy::FREE);
    let expected = (identity.known || strict || version != 0).then_some(types::Expected {
        identity: (identity.known || strict).then_some(identity),
        version,
        strict,
    });
    // SAFETY: The caller supplies a readable descriptor and owned exact base; metadata access is
    // open and release validates type/lifetime/geometry under the owning mutex before
    // retirement.
    unsafe {
        release::<ORDINARY>(s, p.expose_provenance(), expected, size, alignment);
    }
    os::set_errno(saved);
}

#[unsafe(no_mangle)]
pub extern "C" fn irralloc_malloc(n: usize) -> *mut c_void {
    // SAFETY: Only scalar request/alignment and a NULL descriptor are supplied; allocation checks
    // arithmetic and initializes owned storage before returning a raw pointer.
    unsafe { allocation::<true>(n, 16, core::ptr::null(), 0) }
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_calloc(count: usize, size: usize) -> *mut c_void {
    // SAFETY: Only scalar counts and a NULL descriptor are supplied; the helper checks
    // multiplication and initializes newly owned bytes.
    unsafe { calloc_impl(core::ptr::null(), count, size, 0) }
}
/// Allocate a checked product and return zero-initialized storage.
///
/// # Safety
/// `d` and its optional canonical text must remain readable for this call. A
/// successful return transfers ownership of the complete requested extent.
unsafe fn calloc_impl(
    d: *const Descriptor,
    count: usize,
    size: usize,
    version: u32,
) -> *mut c_void {
    os::allocation_failure(0);
    let Some(n) = count.checked_mul(size) else {
        return failed();
    };
    // SAFETY: The descriptor follows the readable foreign ABI contract; multiplication is checked
    // and n bytes belong exclusively to the successful new allocation before zero
    // initialization.
    let p = unsafe { allocation::<false>(n, 16, d, version) };
    if !p.is_null() && !config::ZERO_ON_FREE && !config::ZERO_ON_ALLOC && n != 0 {
        // SAFETY: The descriptor follows the readable foreign ABI contract; multiplication is
        // checked and n bytes belong exclusively to the successful new allocation before
        // zero initialization.
        unsafe {
            core::ptr::write_bytes(p.cast::<u8>(), 0, n);
        }
    }
    p
}
/// # Safety
/// p must be NULL or a pointer to an owned live allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_free(p: *mut c_void) {
    // SAFETY: The caller supplies NULL or an exclusively owned allocation base; free_impl
    // validates lifetime/type/canary and retains any counted references.
    unsafe {
        free_impl::<true>(p, core::ptr::null(), None, None, 0);
    }
}
/// # Safety
/// p must be NULL or owned/live; sizes must follow the allocation API contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_free_sized(p: *mut c_void, size: usize) {
    // SAFETY: The caller supplies an owned base and original size; free_impl validates lifetime,
    // geometry and type before retirement.
    unsafe {
        free_impl::<false>(p, core::ptr::null(), Some(size), None, 0);
    }
}
/// # Safety
/// p must be NULL or owned/live; alignment describes the original allocation.
/// Private C++ adapter boundary, deliberately absent from the ELF export map.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_free_aligned(p: *mut c_void, alignment: usize) {
    // SAFETY: The native adapter supplies an owned base and original alignment; free_impl
    // validates alignment/lifetime/type before retirement.
    unsafe { free_impl::<false>(p, core::ptr::null(), None, Some(alignment), 0) };
}
/// # Safety
/// p must be NULL or owned/live; size and alignment describe the original request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_free_aligned_sized(
    p: *mut c_void,
    alignment: usize,
    size: usize,
) {
    // SAFETY: The caller supplies an owned base with original size/alignment; the helper
    // validates geometry/lifetime/type before retirement.
    unsafe {
        free_impl::<false>(p, core::ptr::null(), Some(size), Some(alignment), 0);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_aligned_alloc(alignment: usize, n: usize) -> *mut c_void {
    // SAFETY: The inputs are scalars with no foreign readable pointer; allocation checks power-
    // of-two alignment and reservation arithmetic before returning new owned storage.
    unsafe { allocation::<false>(n, alignment, core::ptr::null(), 0) }
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_valloc(n: usize) -> *mut c_void {
    irralloc_aligned_alloc(os::PAGE, n)
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_pvalloc(n: usize) -> *mut c_void {
    os::page(n).map_or_else(
        || {
            os::allocation_failure(0);
            failed()
        },
        |size| irralloc_valloc(size),
    )
}
/// # Safety
/// out must point to writable pointer storage; unchanged on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_posix_memalign(
    out: *mut *mut c_void,
    alignment: usize,
    n: usize,
) -> c_int {
    // SAFETY: The caller supplies writable pointer storage; the generic entry has no
    // descriptor and the helper validates output/alignment before allocation.
    unsafe { posix_memalign_impl(core::ptr::null(), out, alignment, n, 0) }
}
/// Allocate aligned storage and publish its base through foreign pointer storage.
///
/// # Safety
/// `d` and its optional text must remain readable. `out` must be null or remain
/// valid writable pointer storage for this call; on success it receives the new
/// owned base. The helper validates pointer alignment and allocation alignment.
unsafe fn posix_memalign_impl(
    d: *const Descriptor,
    out: *mut *mut c_void,
    alignment: usize,
    n: usize,
    version: u32,
) -> c_int {
    os::allocation_failure(0);
    if out.is_null()
        || !out.is_aligned()
        || alignment < core::mem::size_of::<usize>()
        || !alignment.is_power_of_two()
    {
        return os::EINVAL;
    }
    let saved = os::errno();
    // SAFETY: The caller supplies readable descriptor/text or NULL; validated scalar
    // alignment and request geometry are forwarded to the shared allocation path.
    let p = unsafe { allocation::<false>(n, alignment, d, version) };
    let error = if p.is_null() { os::ENOMEM } else { 0 };
    os::set_errno(saved);
    if error == 0 {
        os::check_range(out.expose_provenance(), core::mem::size_of::<*mut c_void>());
        // SAFETY: out is non-NULL/aligned and its range was checked; the ABI caller supplies
        // writable pointer storage and no write occurs on allocation failure.
        unsafe {
            out.write(p);
        }
    }
    error
}
/// # Safety
/// old must be NULL or an owned live allocation, exclusively accessible by caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_realloc(old: *mut c_void, n: usize) -> *mut c_void {
    // SAFETY: The caller supplies NULL or an exclusively owned base; realloc_impl validates
    // lifetime/type before any return or transfer and pins moving storage.
    unsafe { realloc_impl(core::ptr::null(), old, n, 0) }
}
/// Resize an exclusively owned allocation while preserving errno on success.
///
/// # Safety
/// `d` and its optional text must remain readable. `old` is null or an exact
/// live base exclusively owned by the caller; failure preserves that ownership.
unsafe fn realloc_impl(
    d: *const Descriptor,
    old: *mut c_void,
    n: usize,
    version: u32,
) -> *mut c_void {
    let saved = os::errno();
    os::allocation_failure(0);
    // SAFETY: The caller supplies readable descriptor storage and an exclusively owned old base;
    // realloc_inner validates and pins it before transfer, preserving the owner on
    // failure.
    let result = unsafe { realloc_inner(d, old, n, version) };
    if !result.is_null() {
        os::set_errno(saved);
    }
    result
}
/// Build a validated scalar type expectation for an allocator operation.
///
/// # Safety
/// `d` must be null or remain readable for one complete descriptor. `operation`
/// must be one of the internal free, realloc, or reference policy bits.
unsafe fn operation_type(
    d: *const Descriptor,
    version: u32,
    operation: u32,
) -> Option<types::Expected> {
    // SAFETY: The ABI caller supplies readable Descriptor storage or NULL; identity validates its
    // copied layout and does not retain the caller pointer.
    let identity = unsafe { types::identity(d) };
    let strict = free_policy::strict(operation);
    (identity.known || strict || version != 0).then_some(types::Expected {
        identity: (identity.known || strict).then_some(identity),
        version,
        strict,
    })
}
/// Perform the validated owner transition for realloc.
///
/// # Safety
/// `d` and its optional text must remain readable. `old` is null or an exact
/// live base exclusively owned by the caller. The caller must not access the old
/// payload while this operation may move it; failure preserves the old owner.
unsafe fn realloc_inner(
    d: *const Descriptor,
    old: *mut c_void,
    n: usize,
    version: u32,
) -> *mut c_void {
    if old.is_null() {
        // SAFETY: The caller exclusively owns old and supplies readable descriptor storage.
        // Metadata access is open; owner/type/canary checks precede fast returns, moving
        // admission pins the old object, and each state change holds its allocation
        // mutex.
        return unsafe { allocation::<false>(n, 16, d, version) };
    }
    let s = require_state();
    let _access = os::Access::open();
    // SAFETY: The caller exclusively owns old and supplies readable descriptor storage. Metadata
    // access is open; owner/type/canary checks precede fast returns, moving admission
    // pins the old object, and each state change holds its allocation mutex.
    let expected = unsafe { operation_type(d, version, free_policy::REALLOC) };
    let adjusted_request = g::adjusted(n);
    let address = old.expose_provenance();
    let (old_requested, handle, _resize) = loop {
        if let Some(owner) = object_class(s, address) {
            let mut class = owner.lock();
            // SAFETY: The caller exclusively owns old and supplies readable descriptor storage.
            // Metadata access is open; owner/type/canary checks precede fast returns,
            // moving admission pins the old object, and each state change holds its
            // allocation mutex.
            let object = unsafe { class.locate(address, false) };
            {
                let expected = expected.unwrap_or(types::Expected::GENERIC);
                // SAFETY: The held allocation mutex retains its validated permanent handle;
                // metadata access is open and type/version are checked before a fast
                // return or resize mutation.
                unsafe { types::check_realloc(expected, object.type_handle) };
            }
            let Some(adjusted) = adjusted_request else {
                return failed();
            };
            if g::small_class(adjusted) == Some(object.class) {
                // SAFETY: the exact live owner was validated under this same
                // class lock. Matching geometry bounds the new requested tail.
                unsafe { class.resize_in_place(&object, n) };
                return old;
            }
            let Some(resize) = references::ResizeScope::try_enter(state::arena()) else {
                drop(class);
                references::wait_for_admission();
                continue;
            };
            // SAFETY: The caller exclusively owns old and supplies readable descriptor storage.
            // Metadata access is open; owner/type/canary checks precede fast returns,
            // moving admission pins the old object, and each state change holds its
            // allocation mutex.
            unsafe { class.begin_resize(&object) };
            break (object.requested, object.type_handle, resize);
        }
        let mut samples = s.samples.lock();
        if samples.contains(address) {
            // SAFETY: The caller exclusively owns old and supplies readable descriptor storage.
            // Metadata access is open; owner/type/canary checks precede fast returns,
            // moving admission pins the old object, and each state change holds its
            // allocation mutex.
            let object = unsafe { samples.lookup(address, false) };
            {
                let expected = expected.unwrap_or(types::Expected::GENERIC);
                // SAFETY: The held allocation mutex retains its validated permanent handle;
                // metadata access is open and type/version are checked before a fast
                // return or resize mutation.
                unsafe { types::check_realloc(expected, object.type_handle) };
            }
            let Some(adjusted) = adjusted_request else {
                return failed();
            };
            if g::small_class(adjusted) == Some(object.class) {
                // SAFETY: the sampling lock retains this current owned snapshot
                // and matching class geometry bounds the new request.
                unsafe { samples.resize_in_place(object, n) };
                return old;
            }
            let Some(resize) = references::ResizeScope::try_enter(state::arena()) else {
                drop(samples);
                references::wait_for_admission();
                continue;
            };
            // SAFETY: The caller exclusively owns old and supplies readable descriptor storage.
            // Metadata access is open; owner/type/canary checks precede fast returns,
            // moving admission pins the old object, and each state change holds its
            // allocation mutex.
            unsafe { samples.begin_resize(address) };
            break (object.requested, object.type_handle, resize);
        }
        drop(samples);
        let mut large = s.large.lock();
        // SAFETY: The caller exclusively owns old and supplies readable descriptor storage.
        // Metadata access is open; owner/type/canary checks precede fast returns, moving
        // admission pins the old object, and each state change holds its allocation
        // mutex.
        let region = unsafe { large.lookup(address) };
        {
            let expected = expected.unwrap_or(types::Expected::GENERIC);
            // SAFETY: The held allocation mutex retains its validated permanent handle; metadata
            // access is open and type/version are checked before a fast return or resize
            // mutation.
            unsafe { types::check_realloc(expected, region.type_handle) };
        }
        let Some(adjusted) = adjusted_request else {
            return failed();
        };
        if adjusted > g::MAX_SMALL {
            let Some(size) = g::large_size(adjusted) else {
                return failed();
            };
            if size <= region.capacity {
                // SAFETY: The caller exclusively owns old and supplies readable descriptor
                // storage. Metadata access is open; owner/type/canary checks precede fast
                // returns, moving admission pins the old object, and each state change
                // holds its allocation mutex.
                if unsafe { large.resize_in_mapping(address, size, n) } {
                    return old;
                }
                return failed();
            }
        }
        let Some(resize) = references::ResizeScope::try_enter(state::arena()) else {
            drop(large);
            references::wait_for_admission();
            continue;
        };
        // SAFETY: The caller exclusively owns old and supplies readable descriptor storage.
        // Metadata access is open; owner/type/canary checks precede fast returns, moving
        // admission pins the old object, and each state change holds its allocation
        // mutex.
        unsafe { large.begin_resize(address) };
        break (region.requested, region.type_handle, resize);
    };
    // Keep both reservations owned until copying completes. A fixed mremap
    // can destroy its destination before returning ENOMEM, so its failure
    // cannot safely be followed by ordinary replacement cleanup.
    let Some(new) = moving_resize::replace(
        n,
        old_requested,
        // SAFETY: Metadata access is open and the validated type handle is permanent.
        // Moving admission keeps the old allocation pinned throughout replacement.
        || unsafe { allocate(s, n, 16, handle) },
        |new, bytes| {
            os::check_copy(address, new, bytes);
            // SAFETY: The admitted mover pins old and owns the distinct unreturned
            // replacement; check_copy establishes nonoverlap and the selected
            // length fits both live allocation extents.
            unsafe { core::ptr::copy_nonoverlapping(os::ptr(address), os::ptr(new), bytes) };
        },
        // SAFETY: The same live admission pins this exact busy base. Completion
        // clears it under the owning lock and retires it only after a successful
        // transfer that retains its validated type identity.
        |retire| unsafe { finish_resize(s, address, retire) },
    ) else {
        return failed();
    };
    os::ptr(new).cast()
}
/// # Safety
/// Same pointer contract as `irralloc_realloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_reallocarray(
    old: *mut c_void,
    count: usize,
    size: usize,
) -> *mut c_void {
    // SAFETY: The caller supplies NULL or an exclusively owned base; checked/saturated
    // multiplication cannot skip validation of an existing owner.
    unsafe { reallocarray_impl(core::ptr::null(), old, count, size, 0) }
}
/// Resize an exclusively owned allocation to a checked array product.
///
/// # Safety
/// `d` and its optional text must remain readable. `old` is null or an exact
/// live base exclusively owned by the caller; failure preserves that ownership.
unsafe fn reallocarray_impl(
    d: *const Descriptor,
    old: *mut c_void,
    count: usize,
    size: usize,
    version: u32,
) -> *mut c_void {
    // The unallocatable overflow sentinel still validates the existing object.
    // SAFETY: The caller forwards readable descriptor storage and exclusive old ownership;
    // saturation creates a rejected size sentinel without bypassing owner validation.
    unsafe { realloc_impl(d, old, count.saturating_mul(size), version) }
}
/// # Safety
/// A typed query supplies a readable descriptor. Metadata access is open and
/// `handle` is the original record of storage held by an owner or reference.
unsafe fn validate_query(handle: usize, descriptor: *const Descriptor, typed: bool) {
    let expected = if typed {
        types::Expected {
            // SAFETY: the typed-query caller supplies readable descriptor storage.
            identity: Some(unsafe { types::identity(descriptor) }),
            version: 1,
            strict: true,
        }
    } else {
        types::Expected::GENERIC
    };
    // SAFETY: the caller retains this original permanent record, with metadata
    // open; expected contains only validated scalar identity/version values.
    unsafe { types::check_query(expected, handle) };
}

/// # Safety
/// Non-null p is an exact allocation base retained by an owner or reference;
/// for typed queries d is readable. No returned metadata borrow escapes.
unsafe fn usable_size_impl(p: *const c_void, d: *const Descriptor, typed: bool) -> usize {
    if p.is_null() {
        return 0;
    }
    let s = require_state();
    let _access = os::Access::open();
    // SAFETY: the caller retains the exact base; details validates the locked
    // allocation before its immutable original record is used for type checking.
    let (usable, handle) = unsafe { details(s, p.expose_provenance(), false) };
    // SAFETY: the original record remains permanent and the typed descriptor
    // is readable. The caller retains storage throughout the query.
    unsafe { validate_query(handle, d, typed) };
    usable
}

/// # Safety
/// Managed p is retained by an owner or reference; small/sampled inputs may
/// be usable interiors. A typed managed query supplies readable descriptor d.
unsafe fn object_size_impl(p: *const c_void, d: *const Descriptor, typed: bool) -> usize {
    if p.is_null() {
        return 0;
    }
    let Some(s) = state::existing() else {
        return usize::MAX;
    };
    let _access = os::Access::open();
    let address = p.expose_provenance();
    let (size, handle) = if let Some(owner) = object_class(s, address) {
        // SAFETY: the class mutex validates the held allocation's usable interior.
        let object = unsafe { owner.lock().locate_query(address, true) };
        (
            object.requested - (address - object.base),
            object.type_handle,
        )
    } else {
        let mut samples = s.samples.lock();
        if samples.contains(address) {
            // SAFETY: the sampling mutex validates the held usable interior.
            let object = unsafe { samples.lookup_query(address, true) };
            (
                object.requested - (address - object.user),
                object.type_handle,
            )
        } else {
            drop(samples);
            let large = s.large.lock();
            // SAFETY: locked table inspection compares numeric addresses without
            // dereferencing foreign storage. Only an exact retained base is queried.
            if unsafe { large.find(address) }.is_none() {
                return usize::MAX;
            }
            // SAFETY: the table retains the registered base under this same lock.
            let region = unsafe { large.lookup_reference(address) };
            (region.requested, region.type_handle)
        }
    };
    // SAFETY: the caller retains storage; its original permanent record remains
    // live after the allocation lock is released. Typed d is readable.
    unsafe { validate_query(handle, d, typed) };
    size
}

/// # Safety
/// Non-null p is an exact live base retained by its owner or a counted reference.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_malloc_usable_size(p: *mut c_void) -> usize {
    // SAFETY: the caller supplies a held exact base; this is an untyped query.
    unsafe { usable_size_impl(p, core::ptr::null(), false) }
}

/// # Safety
/// Non-null p is held by an owner or reference and d is readable for that call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_malloc_usable_size(
    d: *const Descriptor,
    p: *const c_void,
) -> usize {
    // SAFETY: the caller supplies a held exact base and readable descriptor.
    unsafe { usable_size_impl(p, d, true) }
}

/// # Safety
/// Managed p is a held small/sampled usable interior or exact large base.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_malloc_object_size(p: *const c_void) -> usize {
    // SAFETY: the caller retains managed storage; foreign input is not dereferenced.
    unsafe { object_size_impl(p, core::ptr::null(), false) }
}

/// # Safety
/// Managed p is a held small/sampled usable interior or exact large base;
/// d is readable for a managed non-null input.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_malloc_object_size(
    d: *const Descriptor,
    p: *const c_void,
) -> usize {
    // SAFETY: the caller supplies retained storage and a readable typed descriptor.
    unsafe { object_size_impl(p, d, true) }
}

#[unsafe(no_mangle)]
pub extern "C" fn irralloc_malloc_object_size_fast(p: *const c_void) -> usize {
    if p.is_null() {
        return 0;
    }
    let Some(s) = state::existing() else {
        return usize::MAX;
    };
    let address = p.expose_provenance();
    let _access = os::Access::open();
    if let Some(owner) = object_class(s, address) {
        // SAFETY: the base-pointer contract retains this allocation. The class
        // lock validates its requested extent before any bound is returned.
        let object = unsafe { owner.lock().locate_query(address, false) };
        // SAFETY: the locked lookup recovered the original permanent record.
        unsafe { types::check_query(types::Expected::GENERIC, object.type_handle) };
        return object.requested;
    }
    let mut samples = s.samples.lock();
    if samples.contains(address) {
        // SAFETY: the base-pointer contract retains this registered sample and
        // the owning mutex stabilizes its checked requested extent.
        let sample = unsafe { samples.lookup_query(address, false) };
        // SAFETY: the current sample retains its original permanent record.
        unsafe { types::check_query(types::Expected::GENERIC, sample.type_handle) };
        return sample.requested;
    }
    drop(samples);
    let large = s.large.lock();
    // SAFETY: the region lock stabilizes the initialized table. The fast-query
    // contract reports large/foreign storage as unknown, preserving type checks.
    if unsafe { large.find(address) }.is_some() {
        // SAFETY: the same lock retains this registered exact base and record.
        let region = unsafe { large.lookup_reference(address) };
        // SAFETY: the current entry supplies the original permanent record.
        unsafe { types::check_query(types::Expected::GENERIC, region.type_handle) };
    }
    usize::MAX
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_malloc_trim(_pad: usize) -> c_int {
    let Some(s) = state::existing() else {
        return 0;
    };
    let _access = os::Access::open();
    let saved = os::errno();
    let mut trimmed = false;
    for class in &s.classes {
        // SAFETY: Metadata access is open and each class/domain mutex stabilizes its free lists;
        // trim protects/purges only empty slabs or one-slot quarantined storage.
        trimmed |= unsafe { class.lock().trim() };
    }
    // SAFETY: Metadata access is open and each class/domain mutex stabilizes its free lists; trim
    // protects/purges only empty slabs or one-slot quarantined storage.
    unsafe {
        s.domains
            .lock()
            .visit(|class| trimmed |= class.lock().trim());
    }
    os::set_errno(saved);
    c_int::from(trimmed)
}
#[unsafe(no_mangle)]
pub const extern "C" fn irralloc_mallopt(_parameter: c_int, _value: c_int) -> c_int {
    0
}
#[unsafe(no_mangle)]
pub const extern "C" fn irralloc_malloc_stats() {}
#[repr(C)]
pub struct Mallinfo {
    fields: [c_int; 10],
}
#[repr(C)]
pub struct Mallinfo2 {
    fields: [usize; 10],
}
#[unsafe(no_mangle)]
pub const extern "C" fn irralloc_mallinfo() -> Mallinfo {
    Mallinfo { fields: [0; 10] }
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_mallinfo2() -> Mallinfo2 {
    let mut fields = [0usize; 10];
    if !config::STATS {
        return Mallinfo2 { fields };
    }
    let Some(s) = state::existing() else {
        return Mallinfo2 { fields };
    };
    let _access = os::Access::open();
    for class in &s.classes {
        let data = class.lock();
        fields[4] += data.slab_allocated;
        fields[7] += data.allocated;
    }
    // SAFETY: Metadata access is open and the domain mutex stabilizes permanent class entries;
    // values are copied only while holding each class mutex.
    unsafe {
        s.domains.lock().visit(|class| {
            let data = class.lock();
            fields[4] += data.slab_allocated;
            fields[7] += data.allocated;
        });
    }
    let samples = s.samples.lock();
    fields[4] += samples.mapped;
    fields[7] += samples.allocated;
    drop(samples);
    let data = s.large.lock();
    fields[4] += data.allocated;
    fields[7] += data.allocated;
    fields[5] = fields[4];
    fields[8] = fields[4] - fields[7];
    Mallinfo2 { fields }
}
/// # Safety
/// `file` must be a valid writable FILE*. The private native caller must hold
/// its stream lock and disable thread cancellation until this function returns.
/// FILE callbacks must return normally without changing the cancellation state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_malloc_info_impl(file: *mut c_void) -> c_int {
    // SAFETY: The ABI caller supplies a valid writable FILE; stats snapshots and releases
    // allocator locks before passing its pointer to fwrite.
    unsafe { crate::stats::write(file) }
}
#[unsafe(no_mangle)]
pub extern "C" fn __typed_alloc_v1_set_strict_refcount_type_checking(mode: c_int) -> c_int {
    match mode {
        0 => free_policy::configure(0),
        1 => free_policy::configure(free_policy::REFCOUNT),
        _ => {
            os::set_errno(os::EINVAL);
            -1
        }
    }
}
/// # Safety
/// d and its canonical text must be readable during the call (or d may be NULL).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_malloc(d: *const Descriptor, n: usize) -> *mut c_void {
    // SAFETY: The caller supplies the documented readable descriptor/text or NULL; allocation
    // validates/copies it and initializes newly owned storage.
    unsafe { allocation::<false>(n, 16, d, 1) }
}
/// # Safety
/// d and its canonical text must be readable for this call, as for typed malloc.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_calloc(
    d: *const Descriptor,
    count: usize,
    size: usize,
) -> *mut c_void {
    // SAFETY: The caller supplies readable descriptor/text or NULL; the helper checks
    // multiplication and initializes newly owned bytes before returning.
    unsafe { calloc_impl(d, count, size, 1) }
}
/// # Safety
/// Same descriptor contract as typed malloc; alignment must be a power of two.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_aligned_alloc(
    d: *const Descriptor,
    alignment: usize,
    n: usize,
) -> *mut c_void {
    // SAFETY: The caller supplies readable descriptor/text and scalar alignment;
    // allocation validates both before publishing owned storage.
    unsafe { allocation::<false>(n, alignment, d, 1) }
}
/// # Safety
/// d/text follow typed malloc; out is aligned writable pointer storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_posix_memalign(
    d: *const Descriptor,
    out: *mut *mut c_void,
    alignment: usize,
    n: usize,
) -> c_int {
    // SAFETY: The caller supplies readable descriptor/text and writable pointer storage;
    // the helper validates geometry, preserves errno and writes only on success.
    unsafe { posix_memalign_impl(d, out, alignment, n, 1) }
}
/// # Safety
/// p must be NULL or owned/live; non-NULL d must be readable for non-NULL p.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_free(d: *const Descriptor, p: *mut c_void) {
    // SAFETY: The caller supplies an owned exact base and readable descriptor; free_impl checks
    // recorded type/version/lifetime before retirement.
    unsafe {
        free_impl::<false>(p, d, None, None, 1);
    }
}
/// # Safety
/// p must be NULL or owned/live; d must be readable for non-NULL p.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_free_checked(d: *const Descriptor, p: *mut c_void) {
    // SAFETY: The caller supplies an owned exact base and readable descriptor; free_impl checks
    // recorded type/version/lifetime before retirement.
    unsafe {
        free_impl::<false>(p, d, None, None, 1);
    }
}
/// # Safety
/// p is NULL or an owned live base; d is readable for non-NULL p and size follows
/// the original allocation's sized-deallocation contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_free_sized(
    d: *const Descriptor,
    p: *mut c_void,
    size: usize,
) {
    // SAFETY: The caller supplies an owned base, readable descriptor and original size;
    // the helper validates type/version/geometry before retirement.
    unsafe { free_impl::<false>(p, d, Some(size), None, 1) };
}
/// # Safety
/// p is NULL or an owned live base; d is readable for non-NULL p, and alignment
/// and size describe the original request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_free_aligned_sized(
    d: *const Descriptor,
    p: *mut c_void,
    alignment: usize,
    size: usize,
) {
    // SAFETY: The caller supplies original geometry, descriptor and owned base;
    // type/version/alignment/size checks precede retirement under the owner lock.
    unsafe { free_impl::<false>(p, d, Some(size), Some(alignment), 1) };
}
/// # Safety
/// Private typed C++ adapter: p is NULL or an owned live base, d is readable
/// for non-NULL p and alignment describes the original request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_typed_free_aligned(
    d: *const Descriptor,
    p: *mut c_void,
    alignment: usize,
) {
    // SAFETY: The native adapter forwards a readable descriptor, owned base and
    // original alignment; the shared helper validates before retirement.
    unsafe { free_impl::<false>(p, d, None, Some(alignment), 1) };
}
#[unsafe(no_mangle)]
pub extern "C" fn __typed_alloc_v1_set_strict_free_type_checking(enabled: c_int) -> c_int {
    if enabled != 0 && enabled != 1 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    free_policy::configure(if enabled == 1 { free_policy::FREE } else { 0 })
}
#[unsafe(no_mangle)]
pub extern "C" fn __typed_alloc_v1_set_type_checking(mode: u32) -> c_int {
    free_policy::configure(mode)
}
#[unsafe(no_mangle)]
pub extern "C" fn __typed_alloc_v1_type_checking() -> u32 {
    free_policy::selected()
}
/// # Safety
/// d must be readable; old must be NULL or an exclusively owned live allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_realloc(
    d: *const Descriptor,
    old: *mut c_void,
    n: usize,
) -> *mut c_void {
    // SAFETY: The caller supplies an exclusively owned exact base or NULL and readable
    // descriptor; the helper validates type/version before a fast return or moving
    // transfer.
    unsafe { realloc_impl(d, old, n, 1) }
}
/// # Safety
/// Same pointer/descriptor contract as typed realloc.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_reallocarray(
    d: *const Descriptor,
    old: *mut c_void,
    count: usize,
    size: usize,
) -> *mut c_void {
    // SAFETY: The caller supplies an exclusively owned base or NULL and readable descriptor; the
    // helper validates the owner even for an overflowing request.
    unsafe { reallocarray_impl(d, old, count, size, 1) }
}
/// # Safety
/// p must be held by its owner or a counted reference; out is writable descriptor storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_describe(p: *mut c_void, out: *mut Descriptor) -> c_int {
    // SAFETY: the caller supplies retained storage and the documented output extent.
    unsafe { describe_impl(core::ptr::null(), false, p, out) }
}

/// # Safety
/// Retain p by ownership or a counted reference. For managed p, d is readable;
/// output arguments retain the same extent/alignment contract as the untyped query.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_describe_checked(
    d: *const Descriptor,
    p: *mut c_void,
    out: *mut Descriptor,
) -> c_int {
    // SAFETY: the caller supplies retained storage, readable d and valid outputs.
    unsafe { describe_impl(d, true, p, out) }
}

/// # Safety
/// The caller retains managed p and supplies valid output storage. Typed d
/// is readable; metadata validation and checked copies retain their ABI contracts.
unsafe fn describe_impl(
    d: *const Descriptor,
    typed: bool,
    p: *mut c_void,
    out: *mut Descriptor,
) -> c_int {
    if p.is_null() || out.is_null() || !out.is_aligned() {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let s = require_state();
    let _access = os::Access::open();
    let address = p.expose_provenance();
    // SAFETY: The caller holds an owner or counted reference and supplies writable aligned
    // Descriptor storage. Locked details validates lifetime; the copied permanent record
    // keeps metadata pointers private before the bounded output write.
    let handle = unsafe { details(s, address, false).1 };
    // SAFETY: the caller retains the allocation; details supplied its original
    // permanent record and typed d is readable with metadata open.
    unsafe { validate_query(handle, d, typed) };
    // Keep metadata addresses private, including when hardware sealing is off.
    // SAFETY: Metadata access is open; the validated interned handle names a permanent immutable
    // record, and descriptor returns a copy without exposing a live record borrow.
    let mut descriptor = unsafe { types::descriptor(handle) };
    descriptor.canonical_type = core::ptr::null();
    os::check_range(out.expose_provenance(), core::mem::size_of::<Descriptor>());
    // SAFETY: out is non-NULL/aligned with a checked Descriptor extent; the caller supplies
    // writable storage and the copied value contains no allocator metadata address.
    unsafe {
        out.write(descriptor);
    }
    0
}
/// # Safety
/// p must be held by its owner or a counted reference. A non-NULL out has capacity writable bytes.
/// Returns the required size including NUL; short buffers remain untouched.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_canonical_type(
    p: *mut c_void,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller supplies retained storage and the documented output extent.
    unsafe { canonical_type_impl(core::ptr::null(), false, p, out, capacity) }
}

/// # Safety
/// Retain p by ownership or a counted reference. For managed p, d is readable;
/// output arguments retain the same extent/alignment contract as the untyped query.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_canonical_type_checked(
    d: *const Descriptor,
    p: *mut c_void,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller supplies retained storage, readable d and valid outputs.
    unsafe { canonical_type_impl(d, true, p, out, capacity) }
}

/// # Safety
/// The caller retains managed p and supplies valid output storage. Typed d
/// is readable; metadata validation and checked copies retain their ABI contracts.
unsafe fn canonical_type_impl(
    d: *const Descriptor,
    typed: bool,
    p: *mut c_void,
    out: *mut u8,
    capacity: usize,
) -> usize {
    if p.is_null() || (out.is_null() && capacity != 0) {
        os::set_errno(os::EINVAL);
        return 0;
    }
    let s = require_state();
    let _access = os::Access::open();
    let address = p.expose_provenance();
    // SAFETY: The caller holds an owner or counted reference and supplies writable output
    // capacity or NULL. Locked details retains the permanent canonical record; copy
    // occurs only with sufficient checked nonoverlapping capacity.
    let handle = unsafe { details(s, address, false).1 };
    // SAFETY: the caller retains the allocation; details supplied its original
    // permanent record and typed d is readable with metadata open.
    unsafe { validate_query(handle, d, typed) };
    // SAFETY: The caller holds an owner or counted reference and supplies writable output
    // capacity or NULL. Locked details retains the permanent canonical record; copy
    // occurs only with sufficient checked nonoverlapping capacity.
    let (text, required) = unsafe { types::canonical(handle) };
    if !out.is_null() && capacity >= required {
        os::check_copy(text.expose_provenance(), out.expose_provenance(), required);
        // SAFETY: The output contract supplies writable capacity, required fits it, the permanent
        // canonical text is readable, and check_copy established valid nonoverlapping
        // extents.
        unsafe {
            core::ptr::copy_nonoverlapping(text, out, required);
        }
    }
    required
}
mod stats;
/// Record independent compiler claims before this known type's first routed allocation.
///
/// # Safety
/// `d` and its optional text must remain readable for this call. The caller's
/// compiler/calling convention must establish every claimed property for all
/// allocations and aliases of this exact type and entry version, including
/// resized extents, foreign access and fork descendants using inherited records.
/// Complete claims select probabilistic direct active-canary verification;
/// the allocator does not authenticate the claims or make invalid access safe.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_register_access_assurances(
    d: *const Descriptor,
    mask: u32,
) -> c_int {
    if !access_policy::valid(mask) {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let _failure = os::PreserveAllocationFailure::new();
    let saved = os::errno();
    let s = state::get();
    let _access = os::Access::open();
    // SAFETY: The caller supplies readable descriptor storage; identity copies
    // validated scalars and retains no foreign borrow.
    if !unsafe { types::identity(d) }.known {
        os::set_errno(os::EINVAL);
        return -1;
    }
    // SAFETY: The caller supplies readable descriptor/text. Interning publishes
    // a complete permanent record under the pool lock with metadata access open.
    let Some(handle) = (unsafe { types::intern(s, d, 1) }) else {
        os::set_errno(os::ENOMEM);
        return -1;
    };
    // SAFETY: The descriptor is known and interning returned its permanent
    // record. Atomic registration serializes against first allocation routing.
    match unsafe { types::register_access_assurances(handle, mask) } {
        Ok(()) => {
            os::set_errno(saved);
            0
        }
        Err(error) => {
            os::set_errno(error);
            -1
        }
    }
}
/// Return the original record's compiler claims without transferring ownership.
///
/// # Safety
/// A non-null `p` must be an exact allocation base held by an owner or counted
/// reference throughout this call. Numeric membership does not establish that
/// lifetime. The returned bits describe caller claims, not verified proofs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_access_assurances(p: *const c_void) -> u32 {
    // SAFETY: the caller retains the exact allocation base for the duration of
    // the lookup. The descriptor-free path supplies no descriptor to read.
    unsafe { access_assurances_impl(core::ptr::null(), false, p) }
}

/// # Safety
/// A non-null `p` must be an exact allocation base held by an owner or counted
/// reference throughout this call. For managed storage, `d` and its optional
/// text must remain readable and identify the allocation's original record.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_access_assurances_checked(
    d: *const Descriptor,
    p: *const c_void,
) -> u32 {
    // SAFETY: the caller retains the exact allocation base and supplies the
    // readable descriptor required by the checked lookup.
    unsafe { access_assurances_impl(d, true, p) }
}

/// # Safety
/// A non-null `p` is an exact allocation base retained by an owner or counted
/// reference. When `typed` is true, `d` and its optional text remain readable
/// and identify the allocation's original record.
unsafe fn access_assurances_impl(d: *const Descriptor, typed: bool, p: *const c_void) -> u32 {
    if p.is_null() {
        return 0;
    }
    let saved = os::errno();
    let s = require_state();
    let _access = os::Access::open();
    // SAFETY: The caller holds the exact base live. Locked details validates
    // allocation state and returns its original permanent record, including for
    // reference-held retirement; the record itself never expires.
    let handle = unsafe { details(s, p.expose_provenance(), false).1 };
    // SAFETY: the caller retains the allocation; details supplied its original
    // permanent record and typed d is readable with metadata open.
    unsafe { validate_query(handle, d, typed) };
    // SAFETY: The allocation lookup supplied its permanent handle while
    // metadata access remains open. No payload or metadata pointer is returned.
    let mask = unsafe { types::access_assurances(handle) };
    os::set_errno(saved);
    mask
}
/// # Safety
/// d and its text must be readable for this call. Must precede allocation of this type.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_isolate_type(d: *const Descriptor) -> c_int {
    let _failure = os::PreserveAllocationFailure::new();
    let saved = os::errno();
    let s = state::get();
    let _access = os::Access::open();
    // SAFETY: The ABI caller supplies readable Descriptor storage or NULL; identity validates its
    // copied layout and does not retain the caller pointer.
    if !unsafe { types::identity(d) }.known {
        os::set_errno(os::EINVAL);
        return -1;
    }
    // SAFETY: The ABI caller supplies readable Descriptor/text or NULL; intern bounds text and
    // initializes a committed permanent record under the pool lock before returning its
    // handle.
    let handle = match unsafe { types::intern(s, d, 1) } {
        Some(0) => {
            os::set_errno(os::EINVAL);
            return -1;
        }
        Some(h) => h,
        None => {
            os::set_errno(os::ENOMEM);
            return -1;
        }
    };
    // SAFETY: The caller supplies readable descriptor/text; metadata access is open, intern
    // copies it into a permanent record and the domain mutex serializes registration
    // before allocation routing.
    if unsafe { s.domains.lock().register(handle) } {
        os::set_errno(saved);
        0
    } else {
        -1
    }
}

// A hypothetical future entry version, compiled only for ownership regressions.
// Its descriptor layout remains the current canonical v1 layout; no public v2
// API is exposed by the production library or ELF export map.
#[cfg(irralloc_version_fixture)]
mod version_fixture;

/// # Safety
/// Descriptors must be readable for this call; their text is not accessed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __typed_alloc_v1_allow_alias(
    base: *const Descriptor,
    target: *const Descriptor,
    bidirectional: c_int,
) -> c_int {
    if bidirectional != 0 && bidirectional != 1 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let _failure = os::PreserveAllocationFailure::new();
    let saved = os::errno();
    let s = state::get();
    let _access = os::Access::open();
    // SAFETY: the ABI caller supplies readable descriptors; registration copies
    // their scalar identities under the pool lock and retains no foreign pointer.
    if unsafe { types::register_alias(s, base, target, bidirectional != 0) } {
        os::set_errno(saved);
        0
    } else {
        os::set_errno(os::ENOMEM);
        -1
    }
}

/// Build a validated scalar expectation for a reference operation.
///
/// # Safety
/// `descriptor` must be null or remain readable for one complete descriptor.
/// The caller must already have established the managed allocation's lifetime.
unsafe fn reference_expected(descriptor: *const Descriptor, version: u32) -> types::Expected {
    // SAFETY: only reached for allocator-managed storage; the caller supplies a
    // readable descriptor or NULL, copied without retaining foreign pointers.
    let identity = unsafe { types::identity(descriptor) };
    let strict = free_policy::strict(free_policy::REFCOUNT);
    types::Expected {
        identity: (identity.known || strict).then_some(identity),
        version,
        strict,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_suppress_interior_reference_warning(suppress: c_int) -> c_int {
    if suppress != 0 && suppress != 1 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    runtime::suppress_interior(suppress != 0);
    0
}

fn configure_runtime(result: Result<(), c_int>) -> c_int {
    match result {
        Ok(()) => 0,
        Err(code) => {
            os::set_errno(code);
            -1
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_set_compiler_managed(enabled: c_int) -> c_int {
    if enabled != 0 && enabled != 1 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    configure_runtime(runtime::configure_gc(enabled != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn irralloc_set_zero_on_retire(enabled: c_int) -> c_int {
    if enabled != 0 && enabled != 1 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    configure_runtime(runtime::configure_zero_retired(enabled != 0))
}

/// # Safety
/// For managed storage the caller retains an owner or reference during registration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_refcount_unsafe_allow(p: *mut c_void) -> interop::Token {
    let _failure = os::PreserveAllocationFailure::new();
    let saved = os::errno();
    let Some(s) = state::existing() else {
        return interop::Token::NONE;
    };
    if p.is_null() {
        return interop::Token::NONE;
    }
    let _access = os::Access::open();
    let address = p.expose_provenance();
    // SAFETY: owning allocation locks cover validation and registry publication;
    // no foreign payload is accessed, and copied tokens retain allocation identity.
    let result = unsafe {
        object_class(s, address).map_or_else(
            || {
                let mut samples = s.samples.lock();
                if samples.contains(address) {
                    samples.reference_candidate(address).map_or_else(
                        || s.interop.lock().allow_retired(s, address),
                        |sample| {
                            types::check_allowance(sample.type_handle);
                            s.interop
                                .lock()
                                .allow(s, sample.user, sample.retained, false, false)
                        },
                    )
                } else {
                    drop(samples);
                    let large = s.large.lock();
                    large.containing(address).map_or_else(
                        || s.interop.lock().allow_retired(s, address),
                        |base| {
                            let region = large.lookup_reference(base);
                            types::check_allowance(region.type_handle);
                            s.interop.lock().allow(
                                s,
                                base,
                                region.retained_size,
                                false,
                                region.permanent_address(),
                            )
                        },
                    )
                }
            },
            |owner| {
                let mut class = owner.lock();
                class.reference_candidate(address).map_or_else(
                    || s.interop.lock().allow_retired(s, address),
                    |object| {
                        types::check_allowance(object.type_handle);
                        s.interop
                            .lock()
                            .allow(s, object.base, object.retained, false, false)
                    },
                )
            },
        )
    };
    result.map_or_else(
        || {
            os::set_errno(os::ENOMEM);
            interop::Token::NONE
        },
        |token| {
            os::set_errno(saved);
            token
        },
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn irralloc_refcount_unsafe_revoke(token: interop::Token) {
    let Some(s) = state::existing() else {
        return;
    };
    if token.serial == 0 && token.allocation == 0 {
        return;
    }
    let saved = os::errno();
    let _access = os::Access::open();
    // Compute ownership before taking the registry lock to retain fork order.
    let managed = object_class(s, token.allocation).is_some()
        || s.samples.lock().contains(token.allocation)
        // SAFETY: the region lock bounds metadata comparisons without reading payload.
        || unsafe { s.large.lock().tracks(token.allocation) };
    // SAFETY: the registry lock protects its token/base chains; revocation never
    // accesses allocation payload, including after free/unmap or address reuse.
    unsafe { s.interop.lock().revoke(token, managed) };
    os::set_errno(saved);
}

#[unsafe(no_mangle)]
pub extern "C" fn irralloc_enable_privileged(guard_opt_out: c_int) -> c_int {
    if guard_opt_out != 0 && guard_opt_out != 1 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let saved = os::errno();
    // Complete bootstrap before activation, so its established startup failure
    // contract cannot turn post-activation allocation exhaustion into an abort.
    state::get();
    let result = configure_runtime(runtime::activate_privileged(guard_opt_out != 0));
    if result == 0 {
        os::set_errno(saved);
    }
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn irralloc_enable_privileged_with_flags(flags: u32) -> c_int {
    if flags & !runtime::PRIVILEGED_FLAGS != 0 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let saved = os::errno();
    state::get();
    let result = configure_runtime(runtime::activate_privileged_with_flags(flags));
    if result == 0 {
        os::set_errno(saved);
    }
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn irralloc_privileged_flags() -> u32 {
    runtime::privileged_flags()
}

/// # Safety
/// out points to writable aligned status storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_get_privileged_status(
    out: *mut runtime::PrivilegedStatus,
) -> c_int {
    if out.is_null() || !out.is_aligned() {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let saved = os::errno();
    let value = runtime::status();
    os::check_range(
        out.expose_provenance(),
        core::mem::size_of::<runtime::PrivilegedStatus>(),
    );
    // SAFETY: the ABI caller supplies writable aligned storage; the full scalar
    // extent was checked, and this snapshot contains no metadata pointers.
    unsafe { out.write(value) };
    os::set_errno(saved);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn irralloc_last_allocation_failure() -> u32 {
    os::failure_reason()
}

/// Private version-1 adapter bridge, not a Rust per-type allocation interface.
///
/// # Safety
/// `out` must point to aligned writable storage for one complete Descriptor,
/// exclusively borrowed through this call. Use the matching adapter/DSO version.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_rust_v1_process_descriptor(out: *mut Descriptor) -> c_int {
    if out.is_null() {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let saved = os::errno();
    let previous_failure = os::failure_reason();
    os::allocation_failure(0);
    let Some(descriptor) = rust_allocator::descriptor() else {
        record_allocation_failure();
        return -1;
    };
    os::allocation_failure(previous_failure);
    os::check_range(out.expose_provenance(), core::mem::size_of::<Descriptor>());
    if !out.is_aligned() {
        os::fatal("misaligned Rust process descriptor output");
    }
    // SAFETY: the caller supplies this checked aligned writable extent, with no
    // alias to the local descriptor or allocator-owned metadata.
    unsafe { out.write(descriptor) };
    os::set_errno(saved);
    0
}

// Retained by the combined linker for fixtures, localized by exports.map and
// stripped from production symbols. This is internal metadata, not a C API.
#[unsafe(no_mangle)]
static irralloc_internal_layout: [usize; 7] = [
    2,
    free_policy::FIXTURE_LAYOUT[0],
    free_policy::FIXTURE_LAYOUT[1],
    free_policy::FIXTURE_LAYOUT[2],
    core::mem::size_of::<large::Region>(),
    core::mem::align_of::<large::Region>(),
    free_policy::FIXTURE_LAYOUT[3],
];
