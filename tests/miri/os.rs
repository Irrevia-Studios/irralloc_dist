//! OS model for standalone verification harnesses.
//!
//! Page state and extents are checked, but there are no real kernel mappings,
//! protections, MPK or remaps here. Stored allocation provenance permits strict
//! checking of the real bookkeeping code without integer-to-pointer recovery.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Checked model extents and fixed page geometry bound offsets, page slices and pointer addresses; deterministic seed material uses bounded test-only inputs."
)]
use std::{
    alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error},
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicPtr, AtomicUsize, Ordering},
    },
};
pub const PAGE: usize = 4096;
pub const ENOMEM: i32 = 12;
pub const EINVAL: i32 = 22;
pub const EALREADY: i32 = 114;
pub const EBUSY: i32 = 16;
pub const fn monotonic_seconds() -> u64 {
    1
}
pub const fn allocation_failure(_: u32) {}
pub const RW: i32 = 3;
struct Mapping {
    pointer: AtomicPtr<u8>,
    layout: Layout,
    // 0: mapped/inaccessible, 1: mapped/writable, 2: unmapped.
    pages: Vec<u8>,
}
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: this registry entry uniquely owns the original allocation;
        // cleanup runs only after all workers and metadata/user borrows end.
        unsafe { dealloc(self.pointer.load(Ordering::Relaxed), self.layout) };
    }
}
static MAPPINGS: Mutex<BTreeMap<usize, Mapping>> = Mutex::new(BTreeMap::new());
static SEEDS: AtomicUsize = AtomicUsize::new(0);
thread_local! { static ERRNO: std::cell::Cell<i32> = const { std::cell::Cell::new(0) }; }
pub fn errno() -> i32 {
    ERRNO.with(std::cell::Cell::get)
}
pub fn set_errno(value: i32) {
    ERRNO.with(|cell| cell.set(value));
}
pub fn fatal(message: &str) -> ! {
    panic!("{message}")
}
pub fn abort_now() -> ! {
    panic!("allocator rejected the modeled operation")
}
pub fn diagnostic(bytes: &[u8]) {
    eprint!("{}", String::from_utf8_lossy(bytes));
}
pub fn round(n: usize, alignment: usize) -> Option<usize> {
    if !alignment.is_power_of_two() {
        return None;
    }
    n.checked_add(alignment.checked_sub(1)?)
        .map(|v| v & !(alignment - 1))
}
pub fn page(n: usize) -> Option<usize> {
    round(n, PAGE)
}
pub fn check_range(address: usize, size: usize) {
    assert!(address != 0 && size <= usize::MAX / 2 && address.checked_add(size).is_some());
}
pub fn check_copy(source: usize, destination: usize, size: usize) {
    check_range(source, size);
    check_range(destination, size);
    assert!(size == 0 || source >= destination + size || destination >= source + size);
}
pub fn seed(bytes: &mut [u8]) {
    let sequence = SEEDS.fetch_add(1, Ordering::Relaxed);
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte =
            u8::try_from(sequence.wrapping_mul(19).wrapping_add(i.wrapping_mul(7)) & 255).unwrap();
    }
}
#[allow(
    clippy::unnecessary_wraps,
    reason = "The infallible model retains the real OS reserve signature."
)]
pub fn reserve(size: usize, _: &mut crate::random::Random) -> Option<usize> {
    Some(mapping(size))
}
pub fn mapping(size: usize) -> usize {
    assert!(size != 0 && size.is_multiple_of(PAGE));
    let layout = Layout::from_size_align(size, PAGE).unwrap();
    // SAFETY: a nonzero checked layout is allocated; no reference exists yet.
    let pointer = unsafe { alloc_zeroed(layout) };
    if pointer.is_null() {
        handle_alloc_error(layout);
    }
    // SAFETY: this page-aligned host allocation is still private. Modeled
    // pages begin inaccessible and are unpoisoned when granted access.
    #[cfg(feature = "asan-checks")]
    unsafe {
        crate::asan::set_accessible(pointer, size, false);
    }
    let base = pointer.addr();
    assert!(
        MAPPINGS
            .lock()
            .unwrap()
            .insert(
                base,
                Mapping {
                    pointer: AtomicPtr::new(pointer),
                    layout,
                    pages: vec![0; size / PAGE],
                }
            )
            .is_none()
    );
    base
}
fn extent(mapping: &Mapping, base: usize, address: usize, size: usize) -> usize {
    let offset = address.checked_sub(base).unwrap();
    assert!(
        offset
            .checked_add(size)
            .is_some_and(|end| end <= mapping.layout.size())
    );
    offset
}
pub fn pointer<T>(address: usize) -> *mut T {
    assert!(address.is_multiple_of(std::mem::align_of::<T>()));
    let mappings = MAPPINGS.lock().unwrap();
    let (&base, mapping) = mappings.range(..=address).next_back().unwrap();
    let size = std::mem::size_of::<T>();
    let offset = extent(mapping, base, address, size);
    if size != 0 {
        for &page in &mapping.pages[offset / PAGE..=(offset + size - 1) / PAGE] {
            assert_eq!(page, 1);
        }
    }
    // with_addr retains the original allocation's provenance; no reference to
    // payload memory is created while the registry lock is held.
    let pointer = mapping
        .pointer
        .load(Ordering::Relaxed)
        .with_addr(address)
        .cast();
    drop(mappings);
    pointer
}
pub fn writable(address: usize) -> bool {
    let mappings = MAPPINGS.lock().unwrap();
    let (&base, mapping) = mappings.range(..=address).next_back().unwrap();
    let offset = extent(mapping, base, address, 1);
    let writable = mapping.pages[offset / PAGE] == 1;
    drop(mappings);
    writable
}
pub fn ptr(address: usize) -> *mut u8 {
    pointer(address)
}
pub fn protect(address: usize, size: usize, protection: i32) -> bool {
    if size == 0 {
        return true;
    }
    assert!(address.is_multiple_of(PAGE) && size.is_multiple_of(PAGE));
    assert!(protection == 0 || protection == RW);
    let mut mappings = MAPPINGS.lock().unwrap();
    let (&base, mapping) = mappings.range_mut(..=address).next_back().unwrap();
    let offset = extent(mapping, base, address, size);
    for page in &mut mapping.pages[offset / PAGE..(offset + size) / PAGE] {
        assert_ne!(*page, 2);
        *page = u8::from(protection == RW);
    }
    // SAFETY: the mapping lock serializes shadow updates to these checked pages.
    #[cfg(feature = "asan-checks")]
    unsafe {
        let pointer = mapping.pointer.load(Ordering::Relaxed).wrapping_add(offset);
        crate::asan::set_accessible(pointer, size, protection == RW);
    }
    drop(mappings);
    true
}
pub fn protect_required(address: usize, size: usize, protection: i32) {
    assert!(protect(address, size, protection));
}
pub fn metadata_rw(address: usize, size: usize) -> bool {
    protect(address, size, RW)
}
pub fn install_guard(address: usize, size: usize) {
    assert!(address.is_multiple_of(PAGE) && size.is_multiple_of(PAGE));
    let mappings = MAPPINGS.lock().unwrap();
    let (&base, mapping) = mappings.range(..=address).next_back().unwrap();
    let offset = extent(mapping, base, address, size);
    assert!(
        mapping.pages[offset / PAGE..(offset + size) / PAGE]
            .iter()
            .all(|&p| p == 0)
    );
    drop(mappings);
}
pub fn purge(address: usize, size: usize) {
    if size == 0 {
        return;
    }
    assert!(address.is_multiple_of(PAGE) && size.is_multiple_of(PAGE));
    let mappings = MAPPINGS.lock().unwrap();
    let (&base, mapping) = mappings.range(..=address).next_back().unwrap();
    let offset = extent(mapping, base, address, size);
    assert!(
        mapping.pages[offset / PAGE..(offset + size) / PAGE]
            .iter()
            .all(|&p| p != 2)
    );
    let pointer = mapping.pointer.load(Ordering::Relaxed).with_addr(address);
    #[cfg(feature = "asan-checks")]
    {
        for (index, &state) in mapping.pages[offset / PAGE..(offset + size) / PAGE]
            .iter()
            .enumerate()
        {
            let page = pointer.wrapping_add(index * PAGE);
            // SAFETY: purge models a kernel discard that can zero an
            // inaccessible page. The checked whole page remains owned by this
            // mapping and the lock protects the temporary shadow update.
            unsafe {
                if state == 0 {
                    crate::asan::set_accessible(page, PAGE, true);
                }
                page.write_bytes(0, PAGE);
                if state == 0 {
                    crate::asan::set_accessible(page, PAGE, false);
                }
            }
        }
    }
    #[cfg(not(feature = "asan-checks"))]
    {
        drop(mappings);
        // SAFETY: the model's mapping owns this checked extent; production callers
        // retain no user/metadata borrow when requesting physical discard.
        unsafe { pointer.write_bytes(0, size) };
    }
}
pub fn unmap(address: usize, size: usize) {
    if size == 0 {
        return;
    }
    assert!(address.is_multiple_of(PAGE) && size.is_multiple_of(PAGE));
    let mut mappings = MAPPINGS.lock().unwrap();
    let (&base, mapping) = mappings.range_mut(..=address).next_back().unwrap();
    let offset = extent(mapping, base, address, size);
    for page in &mut mapping.pages[offset / PAGE..(offset + size) / PAGE] {
        assert_ne!(*page, 2);
        *page = 2;
    }
    // SAFETY: the model retains host backing until cleanup. Serialize
    // poisoning the checked pages under the mapping lock.
    #[cfg(feature = "asan-checks")]
    unsafe {
        let pointer = mapping.pointer.load(Ordering::Relaxed).wrapping_add(offset);
        crate::asan::set_accessible(pointer, size, false);
    }
    drop(mappings);
}
pub const fn label(_: usize, _: usize, _: &'static [u8]) {}
pub fn cleanup() {
    MAPPINGS.lock().unwrap().clear();
}
