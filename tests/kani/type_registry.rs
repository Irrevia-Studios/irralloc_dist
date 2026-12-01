//! Verify type metadata in a bounded pool.
#![allow(
    dead_code,
    reason = "Only selected paths through the production modules are verified here."
)]

#[path = "../../src/access_policy.rs"]
mod access_policy;
#[path = "../../src/link_encoding.rs"]
mod link_encoding;
#[path = "../../src/lock.rs"]
mod lock;
#[path = "../../src/types.rs"]
mod types;

mod config {
    pub const TYPE_METADATA_REGION_SIZE: usize = 2 * crate::os::PAGE;
    pub const TRUSTED_CANARY_SAMPLE_RATE: usize = 2;
    pub const TOLERATE_REFCOUNT_TYPE_MISMATCH: bool = false;
    pub const WARNINGS_ARE_ERRORS: bool = true;
}

mod geometry {
    pub const ARENAS: usize = 2;
    pub const CLASSES: usize = 2;
}

mod slab {
    pub struct Lists([usize; 5]);

    impl Lists {
        pub const EMPTY: Self = Self([0; 5]);
    }
}

mod random {
    pub struct Random;

    impl Random {
        pub fn uniform(&mut self, _: usize) -> usize {
            unreachable!("no checks in this model use randomness")
        }
    }
}

mod runtime {
    pub const fn compiler_managed() -> bool {
        false
    }

    pub const fn trusted_checks_forced() -> bool {
        false
    }

    pub const fn quiet_interior() -> bool {
        false
    }
}

mod futex {
    use core::sync::atomic::AtomicU32;

    pub fn wait(_: &AtomicU32, _: u32) {
        unreachable!("the registry model is sequential")
    }

    pub fn wake(_: &AtomicU32, _: u32) {
        unreachable!("the registry model is sequential")
    }
}

mod os {
    use core::{
        mem::{align_of, size_of},
        sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    };

    pub const PAGE: usize = 4096;
    pub const ENOMEM: i32 = 12;
    pub const EINVAL: i32 = 22;
    pub const EBUSY: i32 = 16;
    pub const EALREADY: i32 = 114;
    pub static FAIL_COMMIT: AtomicBool = AtomicBool::new(false);
    static COMMITTED: AtomicUsize = AtomicUsize::new(0);
    static EXPECT_INVALID_RANGE: AtomicBool = AtomicBool::new(false);

    pub fn expect_invalid_range() {
        EXPECT_INVALID_RANGE.store(true, Relaxed);
    }

    #[repr(align(8))]
    struct Storage([u8; PAGE]);
    static mut STORAGE: Storage = Storage([0; PAGE]);

    pub const BASE: usize = 64 * PAGE;

    pub fn round(n: usize, alignment: usize) -> Option<usize> {
        n.checked_next_multiple_of(alignment)
    }

    pub fn page(n: usize) -> Option<usize> {
        round(n, PAGE)
    }

    pub fn metadata_rw(address: usize, size: usize) -> bool {
        let committed = COMMITTED.load(Relaxed);
        assert_eq!(address, BASE + committed);
        assert!(size != 0 && size.is_multiple_of(PAGE));
        let end = committed + size;
        assert!(end <= crate::config::TYPE_METADATA_REGION_SIZE);
        if FAIL_COMMIT.load(Relaxed) {
            return false;
        }
        COMMITTED.store(end, Relaxed);
        true
    }

    pub fn pointer<T>(address: usize) -> *mut T {
        assert!(address >= BASE);
        let offset = address - BASE;
        assert!(offset.is_multiple_of(align_of::<T>()));
        let end = offset + size_of::<T>();
        assert!(end <= COMMITTED.load(Relaxed) && end <= PAGE);
        // SAFETY: The model is sequential and its permanent aligned backing
        // storage is distinct from all descriptors. The complete extent was
        // checked against the committed prefix above.
        unsafe { (&raw mut STORAGE.0).cast::<u8>().add(offset).cast() }
    }

    pub fn ptr(address: usize) -> *mut u8 {
        pointer(address)
    }

    pub fn check_range(address: usize, bytes: usize) {
        assert!(address != 0 && address.checked_add(bytes).is_some());
    }

    pub fn check_copy(source: usize, destination: usize, bytes: usize) {
        check_range(source, bytes);
        check_range(destination, bytes);
        // copy_nonoverlapping checks the real pointers. Pool offsets are
        // modeled numbers and cannot be compared with foreign addresses.
    }

    pub fn set_errno(value: i32) {
        assert_eq!(value, ENOMEM);
    }

    pub fn allocation_failure(reason: u32) {
        assert_eq!(reason, 3);
    }

    pub const fn diagnostic(_: &[u8]) {}

    pub fn fatal(message: &str) -> ! {
        assert!(EXPECT_INVALID_RANGE.load(Relaxed));
        assert_eq!(message, "invalid type metadata range");
        kani::assume(false);
        unreachable!("the fatal path terminates the process")
    }

    pub fn abort_now() -> ! {
        panic!("unexpected type rejection")
    }
}

mod state {
    use crate::{lock::Mutex, os, types::Pool};

    pub struct State {
        pub types: Mutex<Pool>,
    }

    static STATE: State = State {
        // SAFETY: the production pool also starts as zeroed metadata. Its
        // fields are all integers and arrays of integers.
        types: Mutex::new(unsafe { core::mem::zeroed() }),
    };

    pub fn initialize() -> &'static State {
        STATE.types.lock().start = type_base();
        &STATE
    }

    pub const fn get() -> &'static State {
        &STATE
    }

    pub const fn type_base() -> usize {
        os::BASE
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn pool_extension_publishes_only_a_committed_extent() {
    use core::sync::atomic::Ordering::Relaxed;

    let fail_commit: bool = kani::any();
    let bytes: usize = kani::any();
    kani::assume((1..=os::PAGE + 1).contains(&bytes));
    let state = state::initialize();
    let mut pool = state.types.lock();
    let base = state::type_base();
    assert_eq!(pool.allocate(os::PAGE - 3), Some(base));
    assert_eq!(pool.writable, os::PAGE);

    os::FAIL_COMMIT.store(fail_commit, Relaxed);
    let result = pool.allocate(bytes);
    if fail_commit || bytes > os::PAGE {
        assert_eq!(result, None);
        assert_eq!(pool.used, os::PAGE - 3);
        assert_eq!(pool.writable, os::PAGE);
    } else {
        assert_eq!(result, Some(base + os::PAGE));
        assert_eq!(pool.used, os::PAGE + bytes);
        assert_eq!(pool.writable, 2 * os::PAGE);
        types::metadata_range(base + os::PAGE, bytes);
    }
}

#[kani::proof]
#[kani::unwind(45)]
fn metadata_range_requires_an_aligned_base_and_complete_extent() {
    let offset = isize::from(kani::any::<u8>()) - 16;
    let bytes: usize = kani::any();
    let state = state::initialize();
    let base = state::type_base();
    assert_eq!(state.types.lock().allocate(13), Some(base));
    let address = base.checked_add_signed(offset).unwrap();

    let accepted = offset >= 0 && offset % 8 == 0 && offset as u128 + bytes as u128 <= 13;
    if !accepted {
        os::expect_invalid_range();
    }
    types::metadata_range(address, bytes);
    assert!(accepted);
}

#[kani::proof]
#[kani::unwind(8)]
fn fresh_slot_arrays_use_rounded_space_for_every_supported_count() {
    let slots = usize::from(kani::any::<u16>());
    let index = usize::from(kani::any::<u8>());
    kani::assume((1..=256).contains(&slots) && index < slots);

    let state = state::initialize();
    let mut pool = state.types.lock();
    // SAFETY: the locked pool is empty, so this array has no previous owner.
    let base = unsafe { pool.allocate_slots(slots) }.unwrap();
    assert_eq!(base, state::type_base());
    assert_eq!(pool.used, 8 * slots.div_ceil(2));
    assert_eq!(pool.writable, os::PAGE);
    assert_eq!(
        types::slot_pointer(base, slots, index),
        os::pointer::<u32>(base + index * core::mem::size_of::<u32>())
    );
}

#[kani::proof]
#[kani::unwind(8)]
fn detached_slot_arrays_recycle_in_order_and_clear_the_link() {
    let slots: usize = 256;
    let index = usize::from(kani::any::<u8>());
    // Adjacent counts can occupy the same rounded byte size but use different lists.
    let other_slots = 255;
    let state = state::initialize();
    let (first, second) = {
        let mut pool = state.types.lock();
        // SAFETY: the pool is locked and starts empty, so both arrays are fresh.
        unsafe {
            (
                pool.allocate_slots(slots).unwrap(),
                pool.allocate_slots(slots).unwrap(),
            )
        }
    };
    let bytes = slots.div_ceil(2) * 8;
    assert_eq!(first, state::type_base());
    assert_eq!(second, first + bytes);

    // SAFETY: neither array was attached to a slab or written. Both are
    // detached, cleared arrays in this sequential metadata model.
    unsafe {
        types::recycle_slots(first, slots);
        types::recycle_slots(second, slots);
    }

    let mut pool = state.types.lock();
    // SAFETY: the lock excludes other users of the pool and the two detached
    // arrays are the only entries in their slot-count-specific free list.
    unsafe {
        assert_eq!(pool.allocate_slots(other_slots), Some(second + bytes));
        let used = pool.used;
        assert_eq!(pool.allocate_slots(slots), Some(second));
        assert_eq!(pool.allocate_slots(slots), Some(first));
        assert_eq!(pool.used, used);
        assert_eq!(types::slot_pointer(first, slots, index).read(), 0);
        assert_eq!(types::slot_pointer(second, slots, index).read(), 0);
    }
}

fn known_descriptor(identity: u8) -> types::Descriptor {
    types::Descriptor {
        abi_version: 1,
        flags: 1,
        identity: [identity; 32],
        object_size: 16,
        object_alignment: 16,
        canonical_type: core::ptr::null(),
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn interning_owns_the_first_canonical_text_and_reuses_a_matching_record() {
    use types::Descriptor;

    let state = state::initialize();
    let known = Descriptor {
        object_size: kani::any(),
        canonical_type: b"a\0".as_ptr().cast(),
        ..known_descriptor(1)
    };
    let duplicate = Descriptor {
        canonical_type: b"b\0".as_ptr().cast(),
        ..known
    };
    // SAFETY: each descriptor and its canonical text live through interning.
    // The modeled type pool retains every published record permanently.
    unsafe {
        let first = types::intern(state, &known, 1).unwrap();
        assert_ne!(first, 0);
        let used = state.types.lock().used;
        assert_eq!(types::intern(state, &duplicate, 1), Some(first));
        assert_eq!(state.types.lock().used, used);
        let stored = types::descriptor(first);
        assert_eq!(stored.flags, known.flags);
        assert_eq!(stored.identity, known.identity);
        assert_eq!(stored.object_size, known.object_size);
        assert_eq!(stored.object_alignment, known.object_alignment);
        assert_ne!(stored.canonical_type, known.canonical_type);
        assert_eq!(
            core::slice::from_raw_parts(stored.canonical_type.cast::<u8>(), 2),
            b"a\0"
        );
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn separate_entry_versions_get_independent_slab_bins() {
    let state = state::initialize();
    let known = known_descriptor(0);
    // SAFETY: The descriptor is readable. This sequential harness owns the
    // modeled class and uses its current chain head on each insertion.
    unsafe {
        let first_type = types::intern(state, &known, 1).unwrap();
        let second_type = types::intern(state, &known, 2).unwrap();
        assert_ne!(first_type, second_type);
        let owner = 17;
        let (first_bin, fresh) = types::slab_bin(state, first_type, 0, 0, owner, 0).unwrap();
        assert!(fresh);
        let (second_bin, fresh) =
            types::slab_bin(state, second_type, 0, 0, owner, first_bin).unwrap();
        assert!(fresh);
        assert_ne!(first_bin, second_bin);
        assert_eq!((*types::slab_bin_pointer(first_bin)).next, 0);
        assert_eq!((*types::slab_bin_pointer(second_bin)).next, first_bin);
        assert_eq!((*types::slab_bin_pointer(first_bin)).owner, owner);
        assert_eq!((*types::slab_bin_pointer(second_bin)).owner, owner);
        assert_eq!(
            types::slab_bin(state, first_type, 0, 0, owner, second_bin),
            Some((first_bin, false))
        );
    }
}
