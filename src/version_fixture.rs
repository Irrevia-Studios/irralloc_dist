//! Private entry-version fixture; absent from production builds.
use super::{
    Descriptor, allocation, c_void, calloc_impl, free_impl, realloc_impl, reallocarray_impl,
};

/// # Safety
/// d is NULL or readable descriptor/text storage for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_fixture_v2_malloc(d: *const Descriptor, n: usize) -> *mut c_void {
    // SAFETY: The harness supplies readable descriptor/text or NULL. allocation
    // validates and interns it, checks size/alignment and locks the owning path.
    unsafe { allocation::<false>(n, 16, d, 2) }
}

/// # Safety
/// d is NULL or readable descriptor/text storage for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_fixture_v2_calloc(
    d: *const Descriptor,
    count: usize,
    size: usize,
) -> *mut c_void {
    // SAFETY: The harness supplies readable descriptor/text or NULL. calloc_impl
    // checks multiplication, interns the descriptor and zeros the new extent.
    unsafe { calloc_impl(d, count, size, 2) }
}

/// # Safety
/// d is NULL or readable descriptor/text; p is NULL or an owned allocation base.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_fixture_v2_free(d: *const Descriptor, p: *mut c_void) {
    // SAFETY: The harness retains the owner and supplies readable descriptor/text
    // or NULL. free_impl locks and validates ownership, type/version and canaries
    // before mutation; deliberately mismatched entry versions abort there.
    unsafe { free_impl::<false>(p, d, None, None, 2) }
}

/// # Safety
/// d is NULL or readable descriptor/text; p is NULL or an owned allocation base.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_fixture_v2_realloc(
    d: *const Descriptor,
    p: *mut c_void,
    n: usize,
) -> *mut c_void {
    // SAFETY: The harness supplies the same live descriptor and owner obligations
    // as the public realloc entry. realloc_impl validates before fast returns or
    // mutation and pins moving storage until its checked copy completes.
    unsafe { realloc_impl(d, p, n, 2) }
}

/// # Safety
/// d is NULL or readable descriptor/text; p is NULL or an owned allocation base.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn irralloc_fixture_v2_reallocarray(
    d: *const Descriptor,
    p: *mut c_void,
    count: usize,
    size: usize,
) -> *mut c_void {
    // SAFETY: The harness supplies readable descriptor/text and a retained owner
    // or NULL. reallocarray_impl validates ownership/type/version and checks the
    // requested multiplication before entering the serialized realloc path.
    unsafe { reallocarray_impl(d, p, count, size, 2) }
}
