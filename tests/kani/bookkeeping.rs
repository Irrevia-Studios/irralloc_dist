//! Verify bounded slab, sampled-page and large-allocation bookkeeping.
#![allow(
    dead_code,
    reason = "The harness selects operations from the production modules."
)]

#[path = "../../src/canary_cache.rs"]
mod canary_cache;
#[path = "../../src/geometry.rs"]
mod geometry;
#[path = "../../src/large.rs"]
mod large;
#[path = "../../src/memory.rs"]
mod memory;
#[path = "../../src/references.rs"]
mod references;
#[path = "../../src/sampling.rs"]
mod sampling;
#[path = "../../src/slab.rs"]
mod slab;
#[path = "../../src/slot_bitmap.rs"]
mod slot_bitmap;

mod config {
    pub const EXTENDED_SIZE_CLASSES: bool = true;
    pub const LARGE_SIZE_CLASSES: bool = true;
    pub const N_ARENA: usize = 1;
    pub const CLASS_REGION_SIZE: usize = 32 * 1024 * 1024;
    pub const MAX_SMALL: usize = 1 << 17;
    pub const CANARY: usize = if cfg!(slab_canary_layout) { 8 } else { 0 };
    pub const CANARY_CACHE: bool = false;
    pub const ADJACENT_CANARY_ALWAYS: bool = false;
    pub const ADJACENT_CANARY_SAMPLE_RATE: usize = 0;
    pub const EMPTY_CACHE: usize = MAX_SMALL;
    pub const FREE_SLABS_MIN_REUSE_DELAY: usize = 0;
    pub const FREE_SLABS_QUARANTINE_RANDOM_LENGTH: usize = 0;
    pub const GUARD_SLABS_INTERVAL: usize = 1;
    pub const HAS_SLAB_QUARANTINE: bool = false;
    pub const MAX_SHIFT: usize = 17;
    pub const QUARANTINE_MAX_QUEUE: usize = 0;
    pub const QUARANTINE_MAX_RANDOM: usize = 0;
    pub const SLAB_QUARANTINE_MIN_LENGTH: usize = 0;
    pub const SLAB_QUARANTINE_QUEUE_LENGTH: usize = 0;
    pub const SLAB_QUARANTINE_RANDOM_LENGTH: usize = 0;
    pub const SLAB_SELECTION_WINDOW: usize = 1;
    pub const SLOT_RANDOMIZE: bool = false;
    pub const TRACK_SLAB_DIRTY: bool = false;
    pub const WRITE_AFTER_FREE_CHECK: bool = false;
    pub const ZERO_ON_FREE: bool = false;
    pub const STATS: bool = false;
    pub const GUARDED_SLOTS: usize = 2;
    pub const GUARDED_QUARANTINE_LENGTH: usize = 1;
    pub const GUARDED_SAMPLE_RATE: usize = 1;
    pub const GUARD_SIZE_DIVISOR: usize = 2;
    pub const REGION_QUARANTINE_RANDOM_LENGTH: usize = 0;
    pub const REGION_QUARANTINE_QUEUE_LENGTH: usize = 0;
    pub const REGION_QUARANTINE_SKIP_THRESHOLD: usize = 0;
    pub const WARNINGS_ARE_ERRORS: bool = true;
}

mod division {
    pub struct Divider32(u32);
    pub struct Divider64(u64);
    impl Divider32 {
        pub const fn new(divisor: u32) -> Self {
            Self(divisor)
        }
        pub fn divide(&self, n: u32) -> usize {
            (n / self.0) as usize
        }
    }
    impl Divider64 {
        pub const fn new(divisor: u64) -> Self {
            Self(divisor)
        }
        pub fn divide(&self, n: usize) -> usize {
            n / self.0 as usize
        }
    }
}

mod os {
    use crate::{large::Region, slab::Slab};
    use core::{
        mem::MaybeUninit,
        ptr,
        sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU8, Ordering::Relaxed},
    };

    pub const PAGE: usize = 4096;
    pub const BASE: usize = PAGE;
    pub const RW: i32 = 3;
    pub const ENOMEM: i32 = 12;
    pub const TABLE_BASE: usize = 64 * PAGE;
    pub const SLAB_BASE: usize = 256 * PAGE;
    pub const SLAB_META: usize = 512 * PAGE;
    pub const SLAB_SIZE: usize = 5 * PAGE;
    const ENTRIES: usize = 4;
    static RESERVED: AtomicBool = AtomicBool::new(false);
    static WRITABLE: AtomicU8 = AtomicU8::new(0);
    static TABLE: AtomicPtr<Region> = AtomicPtr::new(ptr::null_mut());
    static SLAB: AtomicPtr<SlabStorage> = AtomicPtr::new(ptr::null_mut());
    static SLAB_COMMITTED: AtomicBool = AtomicBool::new(false);
    pub static ERRNO: AtomicI32 = AtomicI32::new(0);
    pub static FAILURE: AtomicU8 = AtomicU8::new(0);

    pub fn model_table(entries: &'static mut [Region; ENTRIES]) {
        assert!(TABLE.swap(entries.as_mut_ptr(), Relaxed).is_null());
    }

    #[repr(C)]
    pub struct SlabStorage {
        header: MaybeUninit<Slab>,
        padding: [u16; 2],
    }

    impl SlabStorage {
        pub const ZERO: Self = Self {
            header: MaybeUninit::zeroed(),
            padding: [0; 2],
        };
    }

    pub fn model_slab(storage: &'static mut SlabStorage) {
        assert!(SLAB.swap(ptr::from_mut(storage), Relaxed).is_null());
    }

    pub fn metadata_rw(address: usize, size: usize) -> bool {
        let slab = SLAB.load(Relaxed);
        if !slab.is_null() {
            assert_eq!(address, SLAB_META);
            assert_eq!(size, PAGE);
            SLAB_COMMITTED.store(true, Relaxed);
        } else {
            assert_eq!(address, TABLE_BASE);
            assert!(size >= ENTRIES * size_of::<Region>());
        }
        true
    }

    pub fn reserve(size: usize, _: &mut crate::random::Random) -> Option<usize> {
        assert_eq!(size, crate::config::GUARDED_SLOTS * 3 * PAGE);
        assert!(!RESERVED.swap(true, Relaxed));
        Some(BASE)
    }

    fn data_page(address: usize, size: usize) -> u8 {
        if address == SLAB_BASE {
            assert_eq!(size, SLAB_SIZE);
            return 4;
        }
        assert!(RESERVED.load(Relaxed));
        assert_eq!(size, PAGE);
        assert!(address == BASE + PAGE || address == BASE + 4 * PAGE);
        if address == BASE + PAGE { 1 } else { 2 }
    }

    pub fn install_guard(address: usize, size: usize) {
        if address == SLAB_BASE + SLAB_SIZE {
            assert_eq!(size, SLAB_SIZE);
            return;
        }
        assert_eq!(size, PAGE);
        assert!([BASE, BASE + 2 * PAGE, BASE + 3 * PAGE, BASE + 5 * PAGE].contains(&address));
    }

    pub fn protect(address: usize, size: usize, protection: i32) -> bool {
        let page = data_page(address, size);
        match protection {
            RW => {
                assert_eq!(WRITABLE.fetch_or(page, Relaxed) & page, 0);
            }
            0 => {
                assert_ne!(WRITABLE.fetch_and(!page, Relaxed) & page, 0);
            }
            _ => panic!("unexpected protection"),
        }
        true
    }

    pub fn protect_required(address: usize, size: usize, protection: i32) {
        assert!(protect(address, size, protection));
    }

    pub fn purge(address: usize, size: usize) {
        assert_eq!(WRITABLE.load(Relaxed) & data_page(address, size), 0);
    }

    pub fn writable(address: usize) -> bool {
        WRITABLE.load(Relaxed) & data_page(address & !(PAGE - 1), PAGE) != 0
    }

    pub fn pointer<T>(address: usize) -> *mut T {
        let slab = SLAB.load(Relaxed);
        if !slab.is_null() {
            assert!(SLAB_COMMITTED.load(Relaxed));
            if size_of::<T>() == size_of::<Slab>() {
                assert_eq!(align_of::<T>(), align_of::<Slab>());
                assert_eq!(address, SLAB_META);
                // SAFETY: the first member is the retained, zero-valid
                // header for the only modeled usable slab.
                return slab.cast();
            }
            assert_eq!(size_of::<T>(), size_of::<[u16; 2]>());
            assert_eq!(align_of::<T>(), align_of::<u16>());
            // SAFETY: the model retains the initialized storage. This points
            // to its trailing metadata pair without creating a reference.
            let padding = unsafe { ptr::addr_of_mut!((*slab).padding).cast::<T>() };
            assert_eq!(address, padding.expose_provenance());
            return padding;
        }
        assert_eq!(size_of::<T>(), size_of::<Region>());
        assert_eq!(align_of::<T>(), align_of::<Region>());
        assert!(address >= TABLE_BASE);
        let offset = address - TABLE_BASE;
        assert!(offset.is_multiple_of(size_of::<Region>()));
        let at = offset / size_of::<Region>();
        assert!(at < ENTRIES);
        let table = TABLE.load(Relaxed);
        assert!(!table.is_null());
        // SAFETY: this checked slot belongs to the live typed table. No
        // production semantic operation accesses a raw payload in this model.
        unsafe { table.add(at).cast() }
    }
    pub fn ptr(_: usize) -> *mut u8 {
        unreachable!("raw payload access is outside this model");
    }
    pub fn page(size: usize) -> Option<usize> {
        round(size, PAGE)
    }
    pub fn round(size: usize, alignment: usize) -> Option<usize> {
        if !alignment.is_power_of_two() {
            return None;
        }
        size.checked_add(alignment - 1)
            .map(|end| end & !(alignment - 1))
    }
    pub fn unmap(_: usize, _: usize) {
        unreachable!("the table is only queried");
    }
    pub fn label(_: usize, _: usize, _: &[u8]) {
        unreachable!("the table is only queried");
    }
    pub fn set_errno(error: i32) {
        ERRNO.store(error, Relaxed);
    }
    pub fn allocation_failure(reason: u32) {
        FAILURE.store(u8::try_from(reason).unwrap(), Relaxed);
    }
    pub fn diagnostic(_: &[u8]) {
        panic!("unexpected diagnostic");
    }
    pub fn fatal(message: &str) -> ! {
        panic!("{message}")
    }
}

mod random {
    #[derive(Default)]
    pub struct Random {
        pub vary: bool,
    }
    impl Random {
        pub fn derive(&mut self, _: &mut Self) {}

        pub fn uniform(&mut self, bound: usize) -> usize {
            assert!(bound <= 2);
            if self.vary && bound == 2 {
                usize::from(kani::any::<bool>())
            } else {
                0
            }
        }
        pub fn u64(&mut self) -> u64 {
            0
        }
    }
}

mod types {
    #[derive(Clone, Copy)]
    pub struct Expected;
    impl Expected {
        pub const GENERIC: Self = Self;
    }
    pub unsafe fn check(_: Expected, _: usize) {}
    pub unsafe fn check_reference(_: Expected, _: usize, _: bool, _: bool) {}
    pub unsafe fn compiler_managed(_: usize) -> bool {
        false
    }
    pub unsafe fn uncounted(_: usize) -> bool {
        false
    }
    pub unsafe fn active_canary_required(_: usize, _: &mut crate::random::Random) -> bool {
        true
    }

    pub const POOL_BYTES: usize = 4096;
    pub struct SlabBin {
        pub owner: usize,
        pub lists: crate::slab::Lists,
        pub next: usize,
    }
    #[derive(Clone, Copy)]
    pub struct Assurances;
    impl Assurances {
        pub const fn compiler_managed(self) -> bool {
            false
        }
        pub const fn write_after_free_check_required(self, _: &mut crate::random::Random) -> bool {
            true
        }
    }
    pub unsafe fn allocation_assurances(_: usize) -> Assurances {
        Assurances
    }
    pub unsafe fn slab_bin(
        _: &crate::state::State,
        _: usize,
        _: usize,
        _: usize,
        _: usize,
        _: usize,
    ) -> Option<(usize, bool)> {
        unreachable!("the slab model selects generic storage")
    }
    pub fn slab_bin_pointer(_: usize) -> *mut SlabBin {
        unreachable!("no modeled type bins")
    }
    pub fn slot_pointer(_: usize, _: usize, _: usize) -> *mut u32 {
        unreachable!("no modeled slab reference array")
    }
    pub unsafe fn recycle_slots(_: usize, _: usize) {
        unreachable!("no modeled slab reference array");
    }
}

mod canary {
    pub struct Keys;
    impl Keys {
        pub const fn value(&self, _: usize, _: usize, _: u64, _: bool) -> u64 {
            0
        }
    }
}

mod state {
    pub struct Pool;
    impl Pool {
        pub const fn lock(&self) -> Self {
            Self
        }
        pub unsafe fn allocate_slots(&mut self, _: usize) -> Option<usize> {
            unreachable!("no modeled slab reference array");
        }
    }
    pub struct State {
        pub canaries: crate::canary::Keys,
        pub slab_start: usize,
        pub types: Pool,
    }
    pub const fn get() -> &'static State {
        &State {
            canaries: crate::canary::Keys,
            slab_start: crate::os::SLAB_BASE,
            types: Pool,
        }
    }
}

mod runtime {
    use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    pub static PRIVILEGED: AtomicBool = AtomicBool::new(false);
    pub static CONSUMED_SLAB_BYTES: AtomicUsize = AtomicUsize::new(0);
    pub static SLAB_CAPACITY_BYTES: AtomicUsize = AtomicUsize::new(0);
    pub fn privileged() -> bool {
        PRIVILEGED.load(Relaxed)
    }
    pub const fn force_guard() -> bool {
        false
    }
    pub const fn zero_retired() -> bool {
        false
    }
    pub const fn allocated(_: usize) {}
    pub const fn retired(_: usize) {}
    pub fn note_slab_pressure(consumed: usize, capacity: usize) {
        CONSUMED_SLAB_BYTES.store(consumed, Relaxed);
        SLAB_CAPACITY_BYTES.store(capacity, Relaxed);
    }
}

mod interop {
    pub const fn force_free(_: usize) -> bool {
        false
    }
    pub const fn update_extent(_: usize, _: usize, _: bool) {}
    pub const fn forget_range(_: usize, _: usize) {}
}

mod padding {
    pub unsafe fn check(_: usize, extent: usize, capacity: usize, _: usize) {
        assert!(extent <= capacity);
    }
}

mod futex {
    use core::sync::atomic::AtomicU32;
    pub fn wait(_: &AtomicU32, _: u32) {
        unreachable!("the sample model is sequential");
    }
    pub fn wake(_: &AtomicU32, _: u32) {
        unreachable!("the sample model is sequential");
    }
}

fn empty_samples() -> sampling::Samples {
    // SAFETY: Samples contains zero-valid scalars, arrays and a modeled RNG
    // without fields. Zero is the production representation for unused slots.
    unsafe { core::mem::zeroed() }
}

#[kani::proof]
#[kani::unwind(8)]
fn cooling_pages_keep_their_type_and_privileged_pages_stay_retired() {
    use core::sync::atomic::Ordering::Relaxed;
    let privileged: bool = kani::any();
    runtime::PRIVILEGED.store(privileged, Relaxed);
    let mut samples = empty_samples();

    // SAFETY: the model exclusively owns the sampling state, with three
    // distinct permanent handles and only exact-base owner releases.
    unsafe {
        let a = samples.allocate(2, 16, 1, 8).unwrap();
        let b = samples.allocate(2, 16, 2, 8).unwrap();
        assert_ne!(a / os::PAGE, b / os::PAGE);
        samples.free(a, None, None);
        samples.free(b, None, None);
        assert_eq!(samples.allocate(2, 16, 3, 8), None);
        let reused = samples.allocate(2, 16, 1, 8);
        if privileged {
            assert_eq!(reused, None);
        } else {
            let reused = reused.unwrap();
            assert_eq!(reused / os::PAGE, a / os::PAGE);
            assert_eq!(samples.lookup(reused, false).type_handle, 1);
        }
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn owner_retirement_keeps_a_sample_until_the_held_reference_releases() {
    let mut samples = empty_samples();
    let expected = types::Expected::GENERIC;
    samples.rng.vary = true;

    // SAFETY: the sample state is exclusive, and this harness owns the
    // original allocation and its one held reference.
    unsafe {
        let p = samples.allocate(2, 16, 1, 8).unwrap();
        samples.reference(p + 7, expected, true);
        samples.free(p, None, None);
        assert!(os::writable(p));
        assert!(samples.reference_candidate(p + 7).is_some());
        assert!(samples.reference_candidate(p + 8).is_none());
        samples.reference(p + 7, expected, false);
        assert!(!os::writable(p));
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn large_lookup_skips_tombstones_and_excludes_unused_extent() {
    let retained = usize::from(kani::any::<u8>()) + 1;
    let distance = usize::from(kani::any::<u16>());
    let forward: bool = kani::any();
    kani::assume(distance <= os::PAGE);

    // SAFETY: both production types contain only zero-valid scalars, arrays
    // and the modeled RNG. A zero Region is an empty table entry.
    let mut entries: [large::Region; 4] = unsafe { core::mem::zeroed() };
    let mut large: large::Large = unsafe { core::mem::zeroed() };
    let p = 18 * os::PAGE;
    let former = 16 * os::PAGE;
    // Both bases hash to bucket 1 in a four-entry table. The first entry was
    // removed after the second probed to bucket 2.
    entries[1].user = 1;
    entries[2].user = p;
    entries[2].base = p - os::PAGE;
    entries[2].length = 3 * os::PAGE;
    entries[2].alignment = os::PAGE;
    entries[2].size = os::PAGE;
    entries[2].capacity = os::PAGE;
    entries[2].requested = retained;
    entries[2].retained_size = retained;
    os::model_table(Box::leak(Box::new(entries)));
    large.initialize(
        os::TABLE_BASE,
        os::TABLE_BASE + large::TABLE_BYTES,
        &mut random::Random::default(),
    );
    large.capacity = 4;
    large.used = 1;
    let address = if forward { p + distance } else { p - distance };
    let expected = (distance == 0 || (forward && distance < retained)).then_some(p);

    // SAFETY: the initialized table snapshot is stable and exclusively
    // owned throughout these numeric-only lookups.
    unsafe {
        assert_eq!(large.find(p), Some(2));
        assert_eq!(large.find(former), None);
        assert_eq!(large.find(1), None);
        assert_eq!(large.containing(address), expected);
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn one_slot_class_reports_exhaustion_and_counts_only_whole_slabs() {
    use core::sync::atomic::Ordering::Relaxed;
    const CLASS: usize = 37;
    let whole_slabs = 1 + usize::from(kani::any::<bool>());
    let whole_slab_bytes = whole_slabs * os::SLAB_SIZE;
    // The suffix can hold neither a usable slab nor a guard slab.
    let region_bytes = whole_slab_bytes + 2 * os::PAGE;
    os::model_slab(Box::leak(Box::new(os::SlabStorage::ZERO)));
    // SAFETY: Class's primitive bookkeeping and modeled cache, RNG and
    // divider representations accept zero. Initialization installs divisors.
    let mut class: slab::Class = unsafe { core::mem::zeroed() };
    class.initialize(
        CLASS,
        0,
        os::SLAB_BASE,
        os::SLAB_META,
        region_bytes,
        &mut random::Random::default(),
    );
    assert_eq!(class.slots, 1);
    let capacity = class.capacity();
    let state = state::get();

    // SAFETY: the model exclusively owns this class and its initialized
    // metadata. Both allocations use the modeled generic type and full slot.
    unsafe {
        let p = class.allocate(state, 0, capacity).unwrap();
        assert_eq!(p, os::SLAB_BASE);
        // One allocation consumes the only slab or adds a guard that consumes
        // the other. The remaining reservation bytes cannot change capacity.
        assert_eq!(runtime::CONSUMED_SLAB_BYTES.load(Relaxed), whole_slab_bytes);
        assert_eq!(runtime::SLAB_CAPACITY_BYTES.load(Relaxed), whole_slab_bytes);
        assert_eq!(class.allocate(state, 0, capacity), None);
        assert_eq!(os::ERRNO.load(Relaxed), os::ENOMEM);
        assert_eq!(os::FAILURE.load(Relaxed), 2);
    }
}

#[kani::proof]
fn slab_metadata_reservation_covers_the_complete_records() {
    let class = usize::from(kani::any::<u8>());
    kani::assume(class < geometry::CLASSES);
    let slots = geometry::SLOTS[class];
    let stride = slab::metadata_size(class);
    let page = os::PAGE;
    let region = geometry::REAL_CLASS_REGION;
    let slab_extent = (geometry::SIZES[class].max(16) * slots).div_ceil(page) * page;
    let slabs = region / slab_extent;
    let metadata = slab::metadata_bytes(region, class);
    let nonce = if class != 0 && config::CANARY != 0 {
        core::mem::size_of::<u64>()
    } else {
        0
    };
    let fields =
        core::mem::size_of::<slab::Slab>() + slots * (2 * core::mem::size_of::<u16>() + nonce);
    let alignment = core::mem::align_of::<slab::Slab>();

    assert!(stride.is_multiple_of(alignment));
    assert!(stride >= fields && stride - fields < alignment);
    assert!(metadata.is_multiple_of(page));
    assert!(metadata >= slabs * stride && metadata - slabs * stride < page);
}
