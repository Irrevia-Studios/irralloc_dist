//! Real allocator bookkeeping under a provenance-preserving OS model.
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Fixed fixture counts, checked model extents and the required LP64 target bound workload counters, page histories and primitive oracle indices."
)]
#![allow(
    clippy::blanket_clippy_restriction_lints,
    clippy::implicit_return,
    clippy::question_mark_used,
    clippy::allow_attributes,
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
    clippy::multiple_unsafe_ops_per_block,
    reason = "Imported allocator modules retain the production crate's documented internal style policy; related unsafe operations share one locally documented extent/lifetime proof."
)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::unwrap_used,
    clippy::panic,
    clippy::missing_assert_message,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::inline_modules,
    reason = "This isolated host harness intentionally uses std, assertions, panic-on-failed-preconditions and status output; failed assumptions must fail the interpreter run."
)]
#![allow(
    dead_code,
    reason = "The harness imports full modules but exercises selected entry points."
)]
#[path = "../../src/access_policy.rs"]
mod access_policy;
#[cfg(feature = "asan-checks")]
mod asan;
#[path = "../../src/canary.rs"]
mod canary;
#[path = "../../src/canary_cache.rs"]
mod canary_cache;
#[path = "../../src/config.rs"]
mod config;
#[path = "../../src/division.rs"]
mod division;
#[path = "../../src/geometry.rs"]
mod geometry;
#[path = "../../src/interop.rs"]
mod interop;
#[path = "../../src/large.rs"]
mod large;
#[path = "../../src/link_encoding.rs"]
mod link_encoding;
#[path = "../../src/lock.rs"]
mod lock;
#[path = "../../src/memory.rs"]
mod memory;
mod os;
#[path = "../../src/padding.rs"]
mod padding;
#[path = "../../src/random.rs"]
mod random;
#[path = "../../src/references.rs"]
mod references;
#[path = "../../src/runtime.rs"]
mod runtime;
#[path = "../../src/sampling.rs"]
mod sampling;
#[path = "../../src/slab.rs"]
mod slab;
#[path = "../../src/slot_bitmap.rs"]
mod slot_bitmap;
#[path = "../../src/types.rs"]
mod types;
mod futex {
    // Yielding without an extra acquire fence preserves the real mutex's
    // atomic synchronization obligations. The Linux syscall ABI is not modeled.
    pub fn wait(gate: &std::sync::atomic::AtomicU32, expected: u32) {
        if gate.load(std::sync::atomic::Ordering::Relaxed) == expected {
            std::thread::yield_now();
        }
    }
    pub const fn wake(_: &std::sync::atomic::AtomicU32, _: u32) {}
}
mod state {
    use crate::{lock::Mutex, types::Pool};
    pub struct State {
        pub slab_start: usize,
        pub canaries: crate::canary::Keys,
        pub type_start: usize,
        pub types: Mutex<Pool>,
        pub interop: Mutex<crate::interop::Registry>,
    }
    pub static STATE: std::sync::OnceLock<Box<State>> = std::sync::OnceLock::new();
    pub fn get() -> &'static State {
        STATE.get().unwrap()
    }
    pub fn type_base() -> usize {
        get().type_start
    }
}
use std::{
    alloc::{Layout, alloc_zeroed, handle_alloc_error},
    collections::BTreeMap,
    sync::Arc,
};
/// # Safety
/// T must accept all-zero bits and have a nonzero layout size.
unsafe fn zero_box<T>() -> Box<T> {
    let layout = Layout::new::<T>();
    // SAFETY: callers use only the allocator's reviewed all-zero-valid Pool,
    // Class, Samples and Large layouts. Allocation is aligned and exclusive.
    let pointer = unsafe { alloc_zeroed(layout) }.cast::<T>();
    if pointer.is_null() {
        handle_alloc_error(layout);
    }
    // SAFETY: the checked allocation uniquely owns a zero-valid initialized T.
    unsafe { Box::from_raw(pointer) }
}
const fn descriptor(id: u8) -> types::Descriptor {
    let mut d = types::unknown();
    d.flags = 1;
    d.identity[31] = id;
    d.object_alignment = 16;
    d.canonical_type = c"miri-record".as_ptr();
    d
}
fn intern(id: u8, version: u32) -> usize {
    let d = descriptor(id);
    // SAFETY: d and static NUL text are readable; global modeled state is live.
    unsafe { types::intern(state::get(), std::ptr::from_ref(&d), version) }.unwrap()
}
fn expected(handle: usize) -> types::Expected {
    // SAFETY: handles come from the live permanent pool, with modeled access open.
    let d = unsafe { types::descriptor(handle) };
    types::Expected {
        identity: Some(types::Identity {
            known: d.flags & 1 != 0,
            digest: d.identity,
        }),
        version: u32::from(handle != 0),
        strict: true,
    }
}
fn primitives() {
    let mut bytes = [0; 25];
    for length in 0..=bytes.len() {
        assert!(memory::all_zero(&bytes[..length]));
        if length != 0 {
            bytes[length - 1] = 1;
            assert!(!memory::all_zero(&bytes[..length]));
            bytes[length - 1] = 0;
        }
    }
    for divisor in [1u64, 3, 7, 48, 4096, u64::from(u32::MAX), u64::MAX] {
        let wide = division::Divider64::new(divisor);
        for value in [
            0,
            1,
            divisor - 1,
            divisor,
            divisor.saturating_add(1),
            u64::MAX,
        ] {
            assert_eq!(
                u64::try_from(wide.divide(usize::try_from(value).unwrap())).unwrap(),
                value / divisor
            );
            if let Ok(divisor) = u32::try_from(divisor) {
                let narrow = u32::try_from(value & u64::from(u32::MAX)).unwrap();
                assert_eq!(
                    division::Divider32::new(divisor).divide(narrow),
                    usize::try_from(narrow / divisor).unwrap()
                );
            }
        }
    }
    for alignment in [16, 32, 64, 4096] {
        for size in [0, 1, 127, 500, 4096, usize::MAX] {
            if let Some(class) = geometry::aligned_class(size, alignment) {
                assert!(geometry::SIZES[class].is_multiple_of(alignment));
            }
        }
    }
    let mut whole = [0; 257];
    let mut chunks = [0; 257];
    random::keystream(&[3; 32], 19, u64::from(u32::MAX), &mut whole);
    random::keystream(&[3; 32], 19, u64::from(u32::MAX), &mut chunks[..256]);
    random::keystream(&[3; 32], 19, u64::from(u32::MAX) + 4, &mut chunks[256..]);
    assert_eq!(whole, chunks);
    let mut value = references::References::ZERO;
    value.increment();
    value.begin_resize();
    value.increment();
    assert!(!value.decrement());
    value.end_resize();
    assert!(value.retire());
    assert!(value.decrement());
}
fn observe(history: &mut BTreeMap<usize, usize>, address: usize, size: usize, handle: usize) {
    for page in address / os::PAGE..=(address + size.saturating_sub(1)) / os::PAGE {
        if let Some(owner) = history.insert(page, handle) {
            assert_eq!(owner, handle);
        }
    }
}
fn slabs(source: &mut random::Random, handles: &[usize], smoke: bool) {
    // SAFETY: Class contains only zero-valid primitive/atomic/reciprocal fields.
    let mut class = unsafe { zero_box::<slab::Class>() };
    let data = os::mapping(4 * 1024 * 1024);
    let meta = os::mapping(64 * 1024);
    class.initialize(36, geometry::ARENAS, data, meta, 4 * 1024 * 1024, source);
    let mut history = BTreeMap::new();
    for _ in 0..if smoke { 1 } else { 2 } {
        let mut held = Vec::new();
        for &handle in handles {
            for _ in 0..if smoke { 1 } else { class.slots } {
                // SAFETY: class is exclusively borrowed; interned handles and
                // model mapping extents remain live through this lifecycle.
                let address =
                    unsafe { class.allocate(state::get(), handle, class.capacity()) }.unwrap();
                observe(&mut history, address, class.size - config::CANARY, handle);
                held.push(address);
            }
        }
        for address in held {
            // SAFETY: each exact live allocation is released once under the
            // same exclusive class borrow; no user pointer borrow remains.
            unsafe {
                let object = class.locate(address, false);
                class.free(object, None, None);
            }
        }
        // SAFETY: class exclusively owns list state; only eligible empty pages purge.
        unsafe {
            class.trim();
        }
    }
    let handle = handles[1];
    // SAFETY: the class is exclusive, handles are valid, and no payload borrow
    // is retained across allocator operations. Reference ownership pins p.
    unsafe {
        let p = class
            .allocate(state::get(), handle, class.capacity())
            .unwrap();
        os::ptr(p).write(0x53);
        class.reference(state::get(), p, expected(handle), true);
        let object = class.locate(p, false);
        class.begin_resize(&object);
        let q = class
            .allocate(state::get(), handle, class.capacity())
            .unwrap();
        std::ptr::copy_nonoverlapping(os::ptr(p), os::ptr(q), 1);
        class.finish_resize(p, true);
        assert_eq!(class.locate_query(p, false).type_handle, handle);
        assert_eq!(os::ptr(p).read(), 0x53);
        assert_eq!(os::ptr(q).read(), 0x53);
        class.reference(state::get(), p, expected(handle), false);
        let object = class.locate(q, false);
        class.free(object, None, None);
        class.trim();
    }
}
fn cached_small(source: &mut random::Random) {
    // SAFETY: Class's primitive cache, bitmaps and dividers accept zero bits.
    // Initialization installs checked geometry before any allocation operation.
    let mut class = unsafe { zero_box::<slab::Class>() };
    class.initialize(
        16,
        0,
        os::mapping(4 * 1024 * 1024),
        os::mapping(64 * 1024),
        4 * 1024 * 1024,
        source,
    );
    // Fill a fresh slab so its boundary slots and both occupied neighbors are
    // exercised deterministically, including cached inactive quarantine tags.
    let mut adjacent = Vec::new();
    for _ in 0..geometry::SLOTS[16] {
        // SAFETY: this exclusive class owns each fresh slot and its live mapping.
        adjacent.push(unsafe { class.allocate(state::get(), 0, class.capacity()).unwrap() });
    }
    adjacent.sort_unstable();
    assert_eq!(adjacent.len(), class.slots);
    for (slot, &address) in adjacent.iter().enumerate() {
        assert_eq!(address, class.start + slot * class.size);
    }
    // SAFETY: the verified contiguous slots are all live in this exclusive
    // class. The fixture has taken no references or payload borrows yet.
    #[cfg(feature = "asan-checks")]
    unsafe {
        asan::slab_bounds(&mut class, &adjacent);
    }
    for p in adjacent {
        // SAFETY: each exact owned base is freed once under the same class
        // owner; no application borrow overlaps neighboring reserved canaries.
        unsafe {
            let object = class.locate(p, false);
            class.free(object, None, None);
        }
    }
    let mut cache = canary_cache::Cache::default();
    cache.initialize(64);
    let identity = canary_cache::SlabKey {
        base: class.start,
        type_handle: 0,
        generation: 7,
    };
    assert_eq!(
        cache.prepare(
            &state::get().canaries,
            0,
            identity,
            63,
            class.start + 63 * 512,
            7,
        ),
        Some(
            state::get()
                .canaries
                .value(class.start + 63 * 512, 0, 7, true)
        )
    );
    assert_eq!(cache.get(0, identity, 63, false), None);
    let inactive = state::get()
        .canaries
        .value(class.start + 63 * 512, 0, 7, false);
    cache.remember_inactive(0, identity, 63, inactive);
    assert_eq!(cache.get(0, identity, 63, false), Some(inactive));
    assert_eq!(cache.get(0, identity, 63, true), None);
    let replacement = canary_cache::SlabKey {
        generation: 8,
        ..identity
    };
    assert_eq!(cache.get(0, replacement, 63, true), None);
    assert_eq!(
        cache.prepare(&state::get().canaries, 256, replacement, 0, class.start, 8),
        Some(state::get().canaries.value(class.start, 0, 8, true))
    );
    assert_eq!(cache.get(0, identity, 63, true), None);
}
fn publication() {
    let handle = intern(90, 1);
    let mut workers = Vec::new();
    for index in 0..4 {
        workers.push(std::thread::spawn(move || {
            let class = lock::Mutex::new(());
            let _guard = class.lock();
            // SAFETY: distinct arena/class indices have distinct locks. The
            // owner is a comparison token here, never dereferenced as a pointer.
            let (bin, fresh) = unsafe {
                types::slab_bin(state::get(), handle, 0, index, 0x1000 + index * os::PAGE, 0)
            }
            .unwrap();
            assert!(fresh);
            // SAFETY: the same unique class lock protects this initialized bin.
            assert_eq!(
                // SAFETY: the same unique class lock protects this initialized bin.
                unsafe {
                    types::slab_bin(
                        state::get(),
                        handle,
                        0,
                        index,
                        0x1000 + index * os::PAGE,
                        bin,
                    )
                }
                .unwrap(),
                (bin, false)
            );
            bin
        }));
    }
    let mut bins: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    bins.sort_unstable();
    bins.dedup();
    assert_eq!(bins.len(), 4);
    let mutex = Arc::new(lock::Mutex::new(0usize));
    let workers: Vec<_> = std::iter::repeat_with(|| {
        let mutex = Arc::clone(&mutex);
        std::thread::spawn(move || {
            for _ in 0..8 {
                *mutex.lock() += 1;
            }
        })
    })
    .take(3)
    .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(*mutex.lock(), 24);
    let held = references::ResizeScope::try_enter(0).unwrap();
    let fork = std::thread::spawn(references::before_fork);
    while references::ResizeScope::try_enter(1).is_some() {
        std::thread::yield_now();
    }
    drop(held);
    fork.join().unwrap();
    references::after_fork();
    assert!(references::ResizeScope::try_enter(0).is_some());
}
fn samples(source: &mut random::Random) {
    // SAFETY: Samples contains only zero-valid scalar arrays, References and Random.
    let mut samples = unsafe { zero_box::<sampling::Samples>() };
    samples.rng.derive(source);
    let mut history = BTreeMap::new();
    let mut held = Vec::new();
    for id in 100..100 + config::GUARDED_SLOTS {
        let handle = intern(u8::try_from(id).unwrap(), 1);
        // SAFETY: samples is exclusive, class/alignment valid and the handle permanent.
        let p = unsafe { samples.allocate(8, 16, handle, geometry::SIZES[8] - config::CANARY) }
            .unwrap();
        #[cfg(feature = "asan-checks")]
        if id == 100 {
            // SAFETY: p is the fresh unborrowed base from this exclusive pool.
            unsafe { asan::sample_probe(&mut samples, p) };
        }
        observe(&mut history, p, geometry::SIZES[8] - config::CANARY, handle);
        held.push((p, handle));
    }
    assert!(
        // SAFETY: the sample pool is exclusive and a new permanent handle is valid.
        unsafe { samples.allocate(8, 16, intern(120, 1), geometry::SIZES[8] - config::CANARY) }
            .is_none()
    );
    for &(p, _) in &held {
        // SAFETY: each exact live page is released once with no retained user borrow.
        unsafe {
            samples.free(p, None, None);
        }
    }
    for &(_, handle) in &held {
        if let Some(p) =
            // SAFETY: the exclusive sample pool may reuse only a matching owner.
            unsafe { samples.allocate(8, 16, handle, geometry::SIZES[8] - config::CANARY) }
        {
            observe(&mut history, p, geometry::SIZES[8] - config::CANARY, handle);
            // SAFETY: p is this newly returned exact owned base.
            unsafe {
                samples.free(p, None, None);
            }
        }
    }
}
fn large(source: &mut random::Random, smoke: bool) {
    // SAFETY: Large contains only zero-valid scalar arrays and primitive Random state.
    let mut table = unsafe { zero_box::<large::Large>() };
    let a = os::mapping(32 * 1024);
    let b = os::mapping(32 * 1024);
    table.initialize(a, b, source);
    let handle = intern(130, 1);
    // Over-aligned small requests use this table even when their logical size
    // is not page-aligned. Mapping padding must not acquire a reference count.
    // SAFETY: this exclusive table owns the fresh reservation. Boundary lookup
    // compares addresses only; no pointer into padding is dereferenced.
    unsafe {
        let size = os::PAGE + 1024;
        let rounded = geometry::large_size(geometry::adjusted(size).unwrap()).unwrap();
        let smaller = os::PAGE + 512;
        let rounded_smaller = geometry::large_size(geometry::adjusted(smaller).unwrap()).unwrap();
        let p = table.allocate(rounded, os::PAGE * 2, handle, size).unwrap();
        assert_eq!(table.containing(p + size - 1), Some(p));
        assert_eq!(table.containing(p + size), None);
        assert_eq!(table.containing(p + os::PAGE * 2 - 1), None);
        table.reference_at(p, p + size - 1, expected(handle), true);
        assert!(table.resize_in_mapping(p, rounded_smaller, smaller));
        assert_eq!(table.lookup_reference(p).requested, smaller);
        assert_eq!(table.lookup_reference(p).size, rounded_smaller);
        assert_eq!(table.containing(p + size - 1), Some(p));
        table.reference_at(p, p + size - 1, expected(handle), false);
        assert!(table.resize_in_mapping(p, rounded_smaller, smaller));
        assert_eq!(table.containing(p + os::PAGE + 512), None);
        // Growth within the same page changes only the logical reference limit.
        assert!(table.resize_in_mapping(p, rounded, size));
        assert_eq!(table.containing(p + size - 1), Some(p));
        assert_eq!(table.containing(p + size), None);
        table.free(p, None, None);
    }
    let mut held = Vec::new();
    for _ in 0..if smoke { 3 } else { 100 } {
        // SAFETY: table ownership is exclusive; page size/alignment and type are valid.
        held.push(unsafe { table.allocate(os::PAGE, os::PAGE, handle, os::PAGE) }.unwrap());
    }
    assert_eq!(table.capacity, if smoke { 128 } else { 256 });
    for p in held {
        // SAFETY: each exact live table entry is accessed and released under this
        // exclusive owner; reference retirement retains the mapped page.
        unsafe {
            os::ptr(p).write(0x63);
            table.reference(p, expected(handle), true);
            table.free(p, None, None);
            assert_eq!(table.lookup_reference(p).references.count(), 1);
            assert_eq!(os::ptr(p).read(), 0x63);
            #[cfg(feature = "asan-checks")]
            let retired_base = os::ptr(p);
            table.reference(p, expected(handle), false);
            assert!(table.find(p).is_none());
            #[cfg(feature = "asan-checks")]
            asan::check_revoked(retired_base, "asan-retired-large");
        }
    }
    // SAFETY: a new live entry stays within its exclusively owned reservation.
    unsafe {
        let p = table
            .allocate(os::PAGE * 2, os::PAGE, handle, os::PAGE * 2)
            .unwrap();
        table.reference(p, expected(handle), true);
        assert!(table.resize_in_mapping(p, os::PAGE, os::PAGE));
        assert_eq!(table.lookup_reference(p).retained_size, os::PAGE * 2);
        assert_eq!(table.containing(p + os::PAGE * 2 - 1), Some(p));
        #[cfg(feature = "asan-checks")]
        let trimmed_page = os::ptr(p + os::PAGE);
        table.reference(p, expected(handle), false);
        assert!(table.resize_in_mapping(p, os::PAGE, os::PAGE));
        #[cfg(feature = "asan-checks")]
        asan::check_revoked(trimmed_page, "asan-large-trim");
        table.free(p, None, None);
    }
}
fn recycled_metadata() {
    // SAFETY: these freshly allocated arrays never attach to a slab. Pool and
    // registry guards serialize their bounded raw accesses; every reference
    // entry is zero before detachment. No raw borrow survives a recycle/pop.
    unsafe {
        // Include the one-slot case: its rounded storage must hold a full link
        // word without leaving encoded bits in the returned reference entries.
        for slots in [1, 2, 63, 256] {
            let first = state::get().types.lock().allocate_slots(slots).unwrap();
            let second = state::get().types.lock().allocate_slots(slots).unwrap();
            types::recycle_slots(first, slots);
            assert_eq!(os::pointer::<usize>(first).read(), first >> 12);
            types::recycle_slots(second, slots);
            assert_eq!(os::pointer::<usize>(second).read(), first ^ (second >> 12));
            for address in [second, first] {
                assert_eq!(
                    state::get().types.lock().allocate_slots(slots),
                    Some(address)
                );
                for slot in 0..slots {
                    assert_eq!(types::slot_pointer(address, slots, slot).read(), 0);
                }
            }
            types::recycle_slots(first, slots);
            types::recycle_slots(second, slots);
        }
        let mut registry = state::get().interop.lock();
        // Detached, nonpermanent allowance nodes recycle while serials remain
        // unique. Use distinct nodes before reusing encoded next/null links.
        let a = registry
            .allow(state::get(), 0x1000, 8, false, false)
            .unwrap();
        let b = registry
            .allow(state::get(), 0x2000, 8, false, false)
            .unwrap();
        registry.revoke(a, true);
        registry.revoke(b, true);
        let c = registry
            .allow(state::get(), 0x3000, 8, false, false)
            .unwrap();
        let d = registry
            .allow(state::get(), 0x4000, 8, false, false)
            .unwrap();
        assert!(c.serial > b.serial && d.serial > c.serial);
        registry.revoke(c, true);
        registry.revoke(d, true);
    }
    assert!(!interop::enabled());
}
const fn generic() -> types::Expected {
    types::Expected {
        identity: None,
        version: 0,
        strict: false,
    }
}
fn new_class(index: usize, source: &mut random::Random) -> Box<slab::Class> {
    // SAFETY: Class's reviewed primitive, atomic and reciprocal fields accept
    // zero bits; initialization installs dividers before any allocation.
    let mut class = unsafe { zero_box::<slab::Class>() };
    class.initialize(
        index,
        geometry::ARENAS,
        os::mapping(4 * 1024 * 1024),
        os::mapping(64 * 1024),
        4 * 1024 * 1024,
        source,
    );
    class
}
fn new_samples(source: &mut random::Random) -> Box<sampling::Samples> {
    // SAFETY: Samples has only zero-valid scalar arrays and inline states.
    let mut samples = unsafe { zero_box::<sampling::Samples>() };
    samples.rng.derive(source);
    samples
}
fn new_large(source: &mut random::Random) -> Box<large::Large> {
    // SAFETY: Large has only zero-valid scalar arrays and RNG state.
    let mut table = unsafe { zero_box::<large::Large>() };
    table.initialize(os::mapping(32768), os::mapping(32768), source);
    table
}
fn aliases() {
    let (a, b, c) = (descriptor(141), descriptor(142), descriptor(143));
    let handle = intern(141, 1);
    // SAFETY: descriptors and their text are live; the actual type handle is
    // permanent and every registry operation holds the production pool lock.
    unsafe {
        assert!(types::register_alias(
            state::get(),
            &raw const a,
            &raw const b,
            false
        ));
        assert!(types::register_alias(
            state::get(),
            &raw const b,
            &raw const c,
            false
        ));
        let b = types::Expected {
            identity: Some(types::identity(&raw const b)),
            version: 1,
            strict: true,
        };
        types::check_reference(b, handle, true, true);
        types::check(b, handle);
        types::check_realloc(b, handle);
        // A->C is registered explicitly; the allocator does not infer it.
        assert!(types::register_alias(
            state::get(),
            &raw const a,
            &raw const c,
            true
        ));
        types::check(expected(handle), intern(143, 1));
    }
}
fn scopes(source: &mut random::Random) {
    let mut class = new_class(16, source);
    // SAFETY: the class is exclusive, all addresses belong to this mapping,
    // no payload borrow outlives a statement and metadata locks follow owner
    // then registry then pool order. Tokens carry the exact allocation identity.
    unsafe {
        let p = class.allocate(state::get(), 0, class.capacity()).unwrap();
        os::ptr(p).write(0x49);
        class.reference(state::get(), p + 1, generic(), true);
        let token = state::get()
            .interop
            .lock()
            .allow(state::get(), p, 504, false, false)
            .unwrap();
        let object = class.locate(p, false);
        class.begin_resize(&object);
        class.finish_resize(p, true);
        assert_eq!(os::ptr(p).read(), 0x49);
        state::get().interop.lock().revoke(token, true);
        class.reference(state::get(), p + 2, generic(), false);
        let p = class.allocate(state::get(), 0, class.capacity()).unwrap();
        class.reference(state::get(), p, generic(), true);
        let first = state::get()
            .interop
            .lock()
            .allow(state::get(), p, 504, false, false)
            .unwrap();
        let second = state::get()
            .interop
            .lock()
            .allow(state::get(), p, 504, false, false)
            .unwrap();
        state::get().interop.lock().revoke(first, true);
        let object = class.locate(p, false);
        class.free(object, None, None);
        state::get().interop.lock().revoke(second, true);
        assert!(!interop::enabled());
    }
    let mut samples = new_samples(source);
    let mut table = new_large(source);
    // SAFETY: exclusive sample/table owners retain these allocations; interior
    // offsets are inside their usable extents. No payload borrow survives free.
    unsafe {
        let p = samples
            .allocate(8, 16, 0, geometry::SIZES[8] - config::CANARY)
            .unwrap();
        samples.reference(p + 1, generic(), true);
        let token = state::get()
            .interop
            .lock()
            .allow(state::get(), p, 120, false, false)
            .unwrap();
        samples.free(p, None, None);
        state::get().interop.lock().revoke(token, true);
        let p = table.allocate(os::PAGE, os::PAGE, 0, os::PAGE).unwrap();
        table.reference_at(p, p + 1, generic(), true);
        let token = state::get()
            .interop
            .lock()
            .allow(state::get(), p, os::PAGE, false, false)
            .unwrap();
        table.begin_resize(p);
        table.finish_resize(p, true);
        assert_eq!(table.lookup_reference(p).references.count(), 1);
        state::get().interop.lock().revoke(token, true);
        table.reference_at(p, p + 2, generic(), false);
    }
}
fn adjacent_pages(source: &mut random::Random, retain: bool) {
    let mut class = new_class(28, source);
    let mut pages = Vec::new();
    for _ in 0..geometry::SLOTS[28] {
        // SAFETY: this exclusively owned class returns fresh page-sized slots.
        pages.push(unsafe { class.allocate(state::get(), 0, class.capacity()).unwrap() });
    }
    pages.sort_unstable();
    // SAFETY: all eight slots in this slab are live and exclusively owned.
    // Retained references are balanced, and no payload access follows free.
    // The middle slot can become protected: its neighbors must not read it.
    unsafe {
        if retain {
            class.reference(state::get(), pages[4], generic(), true);
        }
        let object = class.locate(pages[4], false);
        class.free(object, None, None);
        for i in [3, 5] {
            let object = class.locate(pages[i], false);
            class.free(object, None, None);
        }
        if retain {
            class.reference(state::get(), pages[4], generic(), false);
        }
        for i in [0, 1, 2, 6, 7] {
            let object = class.locate(pages[i], false);
            class.free(object, None, None);
        }
    }
}
fn selected_policy(source: &mut random::Random, destructive: bool) {
    if destructive {
        runtime::configure_zero_retired(true).unwrap();
    } else {
        runtime::configure_gc(true).unwrap();
    }
    adjacent_pages(source, true);
    for index in [16, 36] {
        let mut class = new_class(index, source);
        // SAFETY: exclusive class owner and live model extents; the retained
        // reference pins metadata, including when payload pages become protected.
        unsafe {
            let p = class.allocate(state::get(), 0, class.capacity()).unwrap();
            os::ptr(p).write(0x76);
            class.reference(state::get(), p + 1, generic(), true);
            let object = class.locate(p, false);
            class.free(object, None, None);
            if !destructive {
                assert_eq!(os::ptr(p).read(), 0x76);
            }
            class.reference(state::get(), p + 1, generic(), false);
            let p = class.allocate(state::get(), 0, class.capacity()).unwrap();
            if destructive {
                let object = class.locate(p, false);
                class.free(object, None, None);
            } else {
                class.reference(state::get(), p + 1, generic(), false);
            }
            class.trim();
        }
    }
    let mut samples = new_samples(source);
    let mut table = new_large(source);
    if !destructive {
        // SAFETY: this exclusive table owns the sole compiler reference. An
        // extra tail reference, when present, is balanced before final release.
        unsafe {
            let p = table
                .allocate(os::PAGE * 2, os::PAGE, 0, os::PAGE * 2)
                .unwrap();
            assert!(table.resize_in_mapping(p, os::PAGE, os::PAGE));
            assert_eq!(table.lookup_reference(p).retained_size, os::PAGE);
            table.free(p, None, None);
            let p = table
                .allocate(os::PAGE * 2, os::PAGE, 0, os::PAGE * 2)
                .unwrap();
            table.reference_at(p, p + os::PAGE, generic(), true);
            assert!(table.resize_in_mapping(p, os::PAGE, os::PAGE));
            assert_eq!(table.lookup_reference(p).retained_size, os::PAGE * 2);
            table.reference_at(p, p + os::PAGE, generic(), false);
            assert!(table.resize_in_mapping(p, os::PAGE, os::PAGE));
            assert_eq!(table.lookup_reference(p).retained_size, os::PAGE);
            table.free(p, None, None);
        }
    }
    // SAFETY: exclusive owners retain metadata throughout held-reference
    // retirement; protected payload is never dereferenced by the fixture.
    unsafe {
        let p = samples
            .allocate(8, 16, 0, geometry::SIZES[8] - config::CANARY)
            .unwrap();
        samples.reference(p + 1, generic(), true);
        samples.free(p, None, None);
        samples.reference(p + 1, generic(), false);
        let p = table.allocate(os::PAGE, os::PAGE, 0, os::PAGE).unwrap();
        table.reference_at(p, p + 1, generic(), true);
        table.free(p, None, None);
        table.reference_at(p, p + 1, generic(), false);
    }
}
fn privileged_failure(source: &mut random::Random) {
    // A fresh type has no published arena/class bin. Exhaust the pool before
    // its first allocation, without consuming or publishing a privileged slot.
    let mut failed = new_class(3, source);
    let failed_type = intern(127, 1);
    let used = state::get().types.lock().used;
    state::get().types.lock().used = types::POOL_BYTES;
    let before = runtime::status();
    // SAFETY: the new class is exclusively owned and its model mappings are live.
    assert!(unsafe { failed.allocate(state::get(), failed_type, failed.capacity()) }.is_none());
    assert_eq!(runtime::status().allocated_bytes, before.allocated_bytes);
    assert_eq!(runtime::status().retired_bytes, before.retired_bytes);
    state::get().types.lock().used = used;
    // SAFETY: restoring the unchanged pool high water permits a normal retry;
    // the failed attempt left its slot unreturned and its lists consistent.
    unsafe {
        let p = failed
            .allocate(state::get(), failed_type, failed.capacity())
            .unwrap();
        let object = failed.locate(p, false);
        failed.free(object, None, None);
    }
}
fn assured_waf_policy(
    assurances: types::AllocationAssurances,
    source: &mut random::Random,
    forced: bool,
) {
    let checks = (0..64)
        .filter(|_| assurances.write_after_free_check_required(source))
        .count();
    if forced {
        assert_eq!(checks, 64);
    } else {
        assert!(checks < 64);
    }
}
fn privileged_policy(source: &mut random::Random, smoke: bool) {
    let mut class = new_class(16, source);
    // SAFETY: the class is exclusively owned and both allocations are live.
    // Leave one ordinary dead quarantine entry and one live object in its slab.
    let survivor = unsafe {
        let dead = class.allocate(state::get(), 0, class.capacity()).unwrap();
        let survivor = class.allocate(state::get(), 0, class.capacity()).unwrap();
        let object = class.locate(dead, false);
        class.free(object, None, None);
        survivor
    };
    let assured = intern(241, 1);
    // SAFETY: this exclusively borrowed model class owns a live slot of the
    // original, already frozen record. Keep its claims within this uninterrupted
    // class operation while modeling a concurrent process-policy activation.
    let (claimed, assurances) = unsafe {
        let claimed = class
            .allocate(state::get(), assured, class.capacity())
            .unwrap();
        let handle = class.locate_query(claimed, false).type_handle;
        (claimed, types::allocation_assurances(handle))
    };
    assured_waf_policy(assurances, source, false);
    let flags = if smoke { 0 } else { runtime::TRUSTED_OPT_OUT };
    runtime::activate_privileged_with_flags(flags).unwrap();
    assert_eq!(runtime::privileged_flags(), flags);
    assert_eq!(runtime::trusted_checks_forced(), !smoke);
    assured_waf_policy(assurances, source, !smoke);
    // SAFETY: this known permanent record was registered before routing;
    // modeled metadata remains open and the RNG is exclusively borrowed.
    unsafe {
        assert!(types::uncounted(assured));
        assert!(!types::compiler_managed(assured));
        let checks = (0..64)
            .filter(|_| types::active_canary_required(assured, source))
            .count();
        if smoke {
            assert!(checks < 64);
        } else {
            assert_eq!(checks, 64);
        }
        let object = class.locate(claimed, false);
        class.free(object, Some(expected(assured)), None);
    }
    adjacent_pages(source, false);
    privileged_failure(source);
    let mut samples = new_samples(source);
    let mut table = new_large(source);
    // SAFETY: allocation owners are exclusive and fixture payload references
    // never survive reclamation. Permanent tokens retain only scalar identity.
    unsafe {
        let p = class.allocate(state::get(), 0, class.capacity()).unwrap();
        let object = class.locate(p, false);
        class.free(object, None, None);
        let object = class.locate(survivor, false);
        class.free(object, None, None);
        class.trim();
        // The old quarantine entry must drain too, leaving no writable page
        // behind after the last live object leaves this retiring slab.
        assert!(!os::writable(p));
        let q = class.allocate(state::get(), 0, class.capacity()).unwrap();
        assert_ne!(p, q);
        let object = class.locate(q, false);
        class.free(object, None, None);
        let p = samples
            .allocate(8, 16, 0, geometry::SIZES[8] - config::CANARY)
            .unwrap();
        samples.free(p, None, None);
        let q = samples
            .allocate(8, 16, 0, geometry::SIZES[8] - config::CANARY)
            .unwrap();
        assert_ne!(p, q);
        samples.free(q, None, None);
        let p = table.allocate(os::PAGE, os::PAGE, 0, os::PAGE).unwrap();
        let first = state::get()
            .interop
            .lock()
            .allow(state::get(), p, os::PAGE, false, true)
            .unwrap();
        state::get().interop.lock().revoke(first, true);
        let token = state::get()
            .interop
            .lock()
            .allow(state::get(), p, os::PAGE, false, true)
            .unwrap();
        table.free(p, None, None);
        assert!(table.find(p).is_none());
        state::get().interop.lock().revoke(token, false);
        let token = state::get()
            .interop
            .lock()
            .allow_retired(state::get(), p + 1)
            .unwrap();
        assert_ne!(token.serial, 0);
        state::get().interop.lock().revoke(token, false);
        let q = table.allocate(os::PAGE, os::PAGE, 0, os::PAGE).unwrap();
        assert_ne!(p, q);
        table.free(q, None, None);
        let before = runtime::status();
        let replacement = table.allocate(os::PAGE, os::PAGE, 0, os::PAGE).unwrap();
        table.free(replacement, None, None);
        let after = runtime::status();
        assert!(after.allocated_bytes > before.allocated_bytes);
        assert_eq!(
            after.allocated_bytes - before.allocated_bytes,
            after.retired_bytes - before.retired_bytes
        );
        assert!(table.find(replacement).is_none());
        assert!(!os::writable(replacement));
    }
    assert!(!interop::enabled());
    assert!(runtime::status().retired_bytes > 0);
}
fn access_assurances(smoke: bool) {
    use std::sync::atomic::AtomicU32;
    let mut lottery = random::Random::empty();
    lottery.initialize();
    for mask in 0..=access_policy::ALL {
        assert_eq!(
            access_policy::padding_check_required(mask),
            mask & access_policy::BOUNDS == 0
        );
        let policy = AtomicU32::new(0);
        assert_eq!(access_policy::register(&policy, 8), Err(os::EINVAL));
        access_policy::register(&policy, mask).unwrap();
        access_policy::start(&policy);
        assert_eq!(access_policy::selected(&policy), mask);
        if mask != access_policy::ALL {
            assert!(access_policy::active_canary_required(mask, &mut lottery));
        }
        if mask & (access_policy::LIFETIME | access_policy::USAGE_COVERAGE)
            != access_policy::LIFETIME | access_policy::USAGE_COVERAGE
        {
            assert!(access_policy::write_after_free_check_required(
                mask,
                &mut lottery
            ));
        }
        access_policy::register(&policy, mask).unwrap();
        assert_eq!(
            access_policy::register(&policy, mask ^ 1),
            Err(os::EALREADY)
        );
    }
    assert!(access_policy::active_canary_required(8, &mut lottery));
    // The model supplies reproducible seed material. Exercise both lottery
    // outcomes without corrupting payloads or weakening interpreter checks.
    let checks = (0..256)
        .filter(|_| access_policy::active_canary_required(access_policy::ALL, &mut lottery))
        .count();
    assert!(checks > 0 && checks < 256);
    let handle = intern(240, 1);
    let other_version = intern(240, 2);
    // SAFETY: These are live interned known records in the writable modeled
    // metadata pool. No foreign pointers or mutable record references escape.
    unsafe {
        types::register_access_assurances(handle, access_policy::ALL).unwrap();
        assert_eq!(types::allocation_domain(handle), 1);
        assert_eq!(types::access_assurances(handle), access_policy::ALL);
        assert_eq!(types::access_assurances(other_version), 0);
        assert_eq!(types::allocation_domain(other_version), 1);
        assert_eq!(
            types::register_access_assurances(other_version, 0),
            Err(os::EBUSY)
        );
    }
    for _ in 0..if smoke { 1 } else { 4 } {
        let policy = Arc::new(AtomicU32::new(0));
        let registration = Arc::clone(&policy);
        let allocation = Arc::clone(&policy);
        let first =
            std::thread::spawn(move || access_policy::register(&registration, access_policy::ALL));
        let second = std::thread::spawn(move || {
            access_policy::start(&allocation);
            access_policy::selected(&allocation)
        });
        let result = first.join().unwrap();
        let observed = second.join().unwrap();
        if result.is_ok() {
            assert_eq!(observed, access_policy::ALL);
        } else {
            assert_eq!(result, Err(os::EBUSY));
            assert_eq!(observed, 0);
        }
    }
}

fn trusted_canaries(source: &mut random::Random) {
    let handle = intern(241, 1);
    // SAFETY: This permanent known record has not routed an allocation.
    unsafe {
        types::register_access_assurances(handle, access_policy::ALL).unwrap();
        types::allocation_domain(handle);
    }
    // SAFETY: Class contains only zero-valid primitive/atomic/reciprocal fields.
    let mut class = unsafe { zero_box::<slab::Class>() };
    let data = os::mapping(4 * 1024 * 1024);
    let meta = os::mapping(64 * 1024);
    class.initialize(36, geometry::ARENAS, data, meta, 4 * 1024 * 1024, source);
    // SAFETY: This exclusive modeled class owns its live slot. Each query
    // retains ownership; the compiler owns the uncounted allocation lifetime.
    unsafe {
        let p = class
            .allocate(state::get(), handle, class.capacity())
            .unwrap();
        for _ in 0..32 {
            assert_eq!(class.locate_query(p, false).type_handle, handle);
            types::check_query(expected(handle), handle);
        }
        let object = class.locate(p, false);
        class.free(object, Some(expected(handle)), None);
    }
    // SAFETY: Samples contains only zero-valid scalar arrays, References and Random.
    let mut samples = unsafe { zero_box::<sampling::Samples>() };
    samples.rng.derive(source);
    // SAFETY: This exclusive sample pool owns its live page and type record.
    // Queries keep the owner until the compiler-selected final release.
    unsafe {
        let p = samples
            .allocate(8, 16, handle, geometry::SIZES[8] - config::CANARY)
            .unwrap();
        for _ in 0..32 {
            assert_eq!(samples.lookup_query(p, false).type_handle, handle);
        }
        samples.free(p, Some(expected(handle)), None);
    }
    let covered = intern(242, 1);
    // SAFETY: this exclusive model class retains all storage and permanent
    // records. Coverage alone preserves genuine counted references; typed
    // calls authorize retirement and the final decrement under the same lock.
    unsafe {
        types::register_access_assurances(covered, access_policy::USAGE_COVERAGE).unwrap();
        types::allocation_domain(covered);
        let p = class
            .allocate(state::get(), covered, class.capacity())
            .unwrap();
        class.reference(state::get(), p, expected(covered), true);
        let object = class.locate(p, false);
        class.free(object, Some(expected(covered)), None);
        assert_eq!(class.locate_query(p, false).type_handle, covered);
        class.reference(state::get(), p, expected(covered), false);
    }
}

fn main() {
    let smoke = std::env::args().nth(1).as_deref() == Some("trace-smoke");
    primitives();
    let data = os::mapping(4096);
    // SAFETY: State contains integer fields and a zero-valid Mutex<Pool>.
    let mut initial = unsafe { zero_box::<state::State>() };
    let mut entropy = random::Random::empty();
    entropy.initialize();
    initial.canaries = canary::Keys::new(&mut entropy);
    initial.slab_start = data;
    initial.type_start = os::mapping(config::TYPE_METADATA_REGION_SIZE);
    // SAFETY: State's zero-valid mutex/pool are privately owned during setup;
    // no guard/reference to the protected pool exists before publication.
    unsafe {
        (*initial.types.raw()).start = initial.type_start;
    }
    assert!(state::STATE.set(initial).is_ok());
    access_assurances(smoke);
    recycled_metadata();
    let known = intern(1, 1);
    let zero = intern(0, 1);
    // SAFETY: NULL requests a typed unknown record in the live pool.
    let unknown = unsafe { types::intern(state::get(), std::ptr::null(), 1) }.unwrap();
    assert_ne!(known, intern(1, 2));
    assert_ne!(zero, unknown);
    assert_eq!(known, intern(1, 1));
    let mut source = random::Random::empty();
    source.initialize();
    trusted_canaries(&mut source);
    slabs(
        &mut source,
        &[0, known, zero, unknown, intern(2, 1), intern(1, 2)],
        smoke,
    );
    cached_small(&mut source);
    publication();
    samples(&mut source);
    large(&mut source, smoke);
    aliases();
    scopes(&mut source);
    selected_policy(&mut source, smoke);
    privileged_policy(&mut source, smoke);
    os::cleanup();
    println!("PASS real slab/type/sample/large/reference/mutex bookkeeping under the modeled OS");
}
