//! Permanent descriptors, type-specific slab lists and recyclable reference arrays.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Pool high-water ranges bound record and slot addresses; slot counts are at most 256, text at most 1 MiB and encoded handles fit the 32 GiB offset cap."
)]
use crate::{access_policy, geometry as g, os, slab::Lists, state};
use core::ffi::c_char;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
pub const BUCKETS: usize = 65536;
pub const POOL_BYTES: usize = crate::config::TYPE_METADATA_REGION_SIZE;
const ALIAS_BUCKETS: usize = 1024;
const TEXT_MAX: usize = 1024 * 1024;
const RECORD_MARKER: u64 = 0x6972_7261_6c6c_6f63;
const DESCRIPTOR_ABI_VERSION: u32 = 1;
const TYPED_ALLOC_KNOWN: u32 = 1;
const TYPED_ALLOC_CONTAINS_POINTER: u32 = 2;
const DESCRIPTOR_FLAGS: u32 = TYPED_ALLOC_KNOWN | TYPED_ALLOC_CONTAINS_POINTER;
// Published only while holding the pool lock; readers need no extra lock.
static POOL_LIMIT: AtomicUsize = AtomicUsize::new(0);
#[allow(
    clippy::exhaustive_structs,
    reason = "Fixed version-1 C descriptor layout is constructed by foreign callers."
)]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Descriptor {
    pub abi_version: u32,
    pub flags: u32,
    pub identity: [u8; 32],
    pub object_size: u64,
    pub object_alignment: u64,
    pub canonical_type: *const c_char,
}
const _: () = {
    assert!(
        core::mem::size_of::<Descriptor>() == 64,
        "invalid types invariant: core::mem::size_of::<Descriptor>() == 64"
    );
    assert!(
        core::mem::align_of::<Descriptor>() == 8,
        "invalid types invariant: core::mem::align_of::<Descriptor>() == 8"
    );
};
struct Record {
    marker: u64,
    allocation_version: u32,
    descriptor: Descriptor,
    text_len: usize,
    next: usize,
    // 0: no allocation attempted, 1: ordinary allocation, otherwise pool address.
    domain: AtomicUsize,
    // Independent compiler claims, frozen before the first allocation route.
    access_assurances: AtomicU32,
    // Common arenas plus one row for an optional private domain. Rows and
    // size-class bins are lazy, preserving sharding without a dense cross-product.
    slab_arenas: [AtomicU32; g::ARENAS + 1],
}
struct ArenaBins {
    classes: [AtomicU32; g::CLASSES],
}
pub struct SlabBin {
    pub owner: usize,
    pub lists: Lists,
    pub next: usize,
}
pub struct Pool {
    pub start: usize,
    pub used: usize,
    pub writable: usize,
    pub buckets: [usize; BUCKETS],
    // Reference arrays can be reused after their entire slab is released.
    free_slots: [usize; 257],
    aliases: [usize; ALIAS_BUCKETS],
}
impl Pool {
    /// # Safety
    /// Hold this pool's mutex with metadata access open. Recycled arrays must
    /// have been detached from empty slabs and contain only cleared entries
    /// and an encoded next link. The returned array transfers to one slab.
    pub unsafe fn allocate_slots(&mut self, slots: usize) -> Option<usize> {
        let bytes = slot_bytes(slots);
        let at = self.free_slots[slots];
        if at == 0 {
            return self.allocate(bytes);
        }
        pool_range(at, bytes);
        // SAFETY: The pool lock owns this recycled detached array; slot_bytes and pool_range
        // check its alignment and full extent. Its intrusive link occupies the first
        // aligned word and no live slab retains it.
        let encoded = unsafe { os::pointer::<usize>(at).read() };
        let next = crate::link_encoding::decode(at, encoded);
        if next != 0 {
            pool_range(next, bytes);
            if next == at {
                os::fatal("cyclic reference metadata free list");
            }
        }
        self.free_slots[slots] = next;
        // All reference states were cleared on free; only the link remains.
        // SAFETY: The pool lock owns this recycled detached array; slot_bytes and pool_range
        // check its alignment and full extent. Its intrusive link occupies the first
        // aligned word and no live slab retains it.
        unsafe { os::pointer::<usize>(at).write(0) };
        Some(at)
    }
    pub fn allocate(&mut self, n: usize) -> Option<usize> {
        let at = os::round(self.used, 8)?;
        let end = at.checked_add(n)?;
        // Zero is the absent handle, so offset/8 + 1 must fit in u32.
        // The final eight-byte unit of a 32 GiB pool cannot be a new base.
        if end > POOL_BYTES || at / 8 >= 4_294_967_295 {
            os::set_errno(os::ENOMEM);
            os::allocation_failure(3);
            return None;
        }
        let committed = os::page(end)?;
        if committed > self.writable {
            if !os::metadata_rw(self.start + self.writable, committed - self.writable) {
                return None;
            }
            self.writable = committed;
        }
        self.used = end;
        POOL_LIMIT.store(end, Ordering::Release);
        Some(self.start + at)
    }
    /// Check one directed alias registration.
    ///
    /// # Safety
    /// Hold this pool's mutex with metadata access open. Every nonzero alias
    /// chain link must identify a fully initialized permanent pool node.
    unsafe fn allows(&self, base: Identity, target: Identity) -> bool {
        let mut at = self.aliases[alias_bucket(base, target)];
        let mut remaining = self.used / core::mem::size_of::<Alias>();
        while at != 0 {
            if remaining == 0 {
                os::fatal("cyclic alias registry");
            }
            remaining -= 1;
            pool_range(at, core::mem::size_of::<Alias>());
            // SAFETY: the pool lock protects this fully initialized permanent
            // node; pool_range bounds its alignment/extent and traversal is bounded.
            let node = unsafe { &*os::pointer::<Alias>(at) };
            if node.base == base && node.target == target {
                return true;
            }
            at = node.next;
        }
        false
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    pub known: bool,
    pub digest: [u8; 32],
}
struct Alias {
    base: Identity,
    target: Identity,
    next: usize,
}
// Pool allocation rounds to eight bytes. Rust field ordering may change sizes
// and offsets but must not introduce a stronger alignment into pooled records.
const _: () = {
    assert!(
        core::mem::align_of::<Record>() <= 8,
        "pool record alignment exceeds eight bytes"
    );
    assert!(
        core::mem::align_of::<ArenaBins>() <= 8,
        "pool record alignment exceeds eight bytes"
    );
    assert!(
        core::mem::align_of::<SlabBin>() <= 8,
        "pool record alignment exceeds eight bytes"
    );
    assert!(
        core::mem::align_of::<Alias>() <= 8,
        "pool record alignment exceeds eight bytes"
    );
};
fn alias_bucket(base: Identity, target: Identity) -> usize {
    let mut hash = usize::from(base.known) | (usize::from(target.known) << 1);
    for byte in base.digest.into_iter().chain(target.digest) {
        hash = hash.rotate_left(7) ^ usize::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash & (ALIAS_BUCKETS - 1)
}
/// Register one or both directed scalar identity aliases.
///
/// # Safety
/// Metadata access must be open in initialized `s`. Both non-null descriptors
/// must remain readable for this call. Their canonical text is not accessed and
/// no foreign pointer is retained.
pub unsafe fn register_alias(
    s: &state::State,
    base: *const Descriptor,
    target: *const Descriptor,
    bidirectional: bool,
) -> bool {
    // SAFETY: the caller supplies readable descriptors or NULL; identity copies
    // validated scalars and never reads or retains their canonical text pointers.
    let (base, target) = unsafe { (identity(base), identity(target)) };
    if base == target {
        return true;
    }
    let pairs = [(base, target), (target, base)];
    let mut pool = s.types.lock();
    let mut needed = [(base, target); 2];
    let mut count = 0;
    for &(from, to) in &pairs[..if bidirectional { 2 } else { 1 }] {
        // SAFETY: the pool lock stabilizes every permanent checked alias node.
        if !unsafe { pool.allows(from, to) } {
            needed[count] = (from, to);
            count += 1;
        }
    }
    if count == 0 {
        return true;
    }
    // Allocate the entire update before publishing either direction.
    let Some(address) = pool.allocate(count * core::mem::size_of::<Alias>()) else {
        return false;
    };
    for (index, &(from, to)) in needed[..count].iter().enumerate() {
        let at = address + index * core::mem::size_of::<Alias>();
        let bucket = alias_bucket(from, to);
        // SAFETY: the pool owns this fresh aligned committed node, disjoint
        // from all published nodes. Initialization precedes locked publication.
        unsafe {
            os::pointer::<Alias>(at).write(Alias {
                base: from,
                target: to,
                next: pool.aliases[bucket],
            });
        }
        pool.aliases[bucket] = at;
    }
    true
}
#[derive(Clone, Copy)]
pub struct Expected {
    pub identity: Option<Identity>,
    pub version: u32,
    pub strict: bool,
}
impl Expected {
    pub const GENERIC: Self = Self {
        identity: None,
        version: 0,
        strict: false,
    };
}
/// Copy and validate a foreign descriptor's scalar layout.
///
/// # Safety
/// A non-null `pointer` must remain readable for one complete `Descriptor`. This
/// function does not read or retain its canonical text pointer.
pub unsafe fn read(pointer: *const Descriptor) -> Descriptor {
    if pointer.is_null() {
        return unknown();
    }
    os::check_range(
        pointer.expose_provenance(),
        core::mem::size_of::<Descriptor>(),
    );
    // SAFETY: The foreign caller supplies a readable non-NULL descriptor.
    // check_range excludes arithmetic overflow. read_unaligned accommodates
    // the ABI storage alignment.
    let descriptor = unsafe { pointer.read_unaligned() };
    if descriptor.abi_version != DESCRIPTOR_ABI_VERSION || descriptor.flags & !DESCRIPTOR_FLAGS != 0
    {
        os::fatal("unsupported type descriptor");
    }
    let known_identity = descriptor.flags & TYPED_ALLOC_KNOWN != 0;
    if !known_identity
        && (descriptor.identity != [0; 32]
            || descriptor.object_size != 0
            || descriptor.object_alignment != 0
            || descriptor.flags != 0)
    {
        os::fatal("invalid unknown type descriptor");
    }
    if known_identity
        && descriptor.object_alignment != 0
        && !descriptor.object_alignment.is_power_of_two()
    {
        os::fatal("invalid type alignment");
    }
    descriptor
}
pub const fn unknown() -> Descriptor {
    Descriptor {
        abi_version: DESCRIPTOR_ABI_VERSION,
        flags: 0,
        identity: [0; 32],
        object_size: 0,
        object_alignment: 0,
        canonical_type: c"unknown".as_ptr(),
    }
}
/// # Safety
/// Non-null `p` must point to a readable descriptor for this call.
pub unsafe fn identity(p: *const Descriptor) -> Identity {
    if p.is_null() {
        return Identity {
            known: false,
            digest: [0; 32],
        };
    }
    // SAFETY: The caller supplies the documented readable foreign descriptor or NULL; read copies
    // and validates its scalar layout before deriving identity.
    let descriptor = unsafe { read(p) };
    Identity {
        known: descriptor.flags & TYPED_ALLOC_KNOWN != 0,
        digest: descriptor.identity,
    }
}
/// Copy the immutable descriptor stored in a permanent record.
///
/// # Safety
/// Metadata access must be open. `handle` must be zero or identify a permanent
/// interned record.
pub unsafe fn descriptor(handle: usize) -> Descriptor {
    if handle == 0 {
        unknown()
    } else {
        // SAFETY: The interned handle is zero or a permanent immutable Record; record() verifies
        // pool alignment/extent/marker while metadata access is open.
        unsafe { (*record(handle)).descriptor }
    }
}
fn slot_bytes(slots: usize) -> usize {
    if slots == 0 || slots > 256 {
        os::fatal("invalid type slot count")
    }
    // Eight-byte alignment leaves room for the recycled array's next link.
    (slots * core::mem::size_of::<u32>() + 7) & !7
}
fn encode_pool(handle: usize, bytes: usize) -> u32 {
    if handle == 0 {
        return 0;
    }
    pool_range(handle, bytes);
    u32::try_from((handle - state::type_base()) / 8 + 1)
        .unwrap_or_else(|_| os::fatal("type handle exceeds compressed range"))
}
fn decode_pool(value: u32, bytes: usize) -> usize {
    if value == 0 {
        return 0;
    }
    let handle = state::type_base()
        + (usize::try_from(value).unwrap_or_else(|_| os::fatal("unsupported handle width")) - 1)
            * 8;
    pool_range(handle, bytes);
    handle
}
/// # Safety
/// Metadata access must be open. `address` must be a detached pool array of
/// `slots` cleared reference entries, with no live, quarantined or retained
/// allocation referring to it. Recycle each detached array exactly once.
pub unsafe fn recycle_slots(address: usize, slots: usize) {
    pool_range(address, slot_bytes(slots));
    let mut pool = state::get().types.lock();
    // Caller detached this array from an entirely released slab. Every entry
    // is zero and no live object can retain a reference to it.
    // SAFETY: The caller detached this checked array from a wholly empty slab; the pool lock
    // excludes recycling races and no live/quarantined slot can retain it.
    unsafe {
        os::pointer::<usize>(address).write(crate::link_encoding::encode(
            address,
            pool.free_slots[slots],
        ));
    };
    pool.free_slots[slots] = address;
}
fn pool_range(address: usize, bytes: usize) {
    let base = state::type_base();
    let limit = POOL_LIMIT.load(Ordering::Acquire);
    if base == 0
        || address < base
        || !address.is_multiple_of(8)
        || address
            .checked_sub(base)
            .and_then(|n| n.checked_add(bytes))
            .is_none_or(|n| n > limit)
    {
        os::fatal("invalid type metadata range")
    }
}

/// Validate and return a permanent type-record pointer.
///
/// # Safety
/// Metadata access must be open. `handle` must identify a published interned
/// record and remain within the permanent type pool.
unsafe fn record(handle: usize) -> *const Record {
    pool_range(handle, core::mem::size_of::<Record>());
    let p = os::pointer::<Record>(handle);
    // SAFETY: pool_range checks alignment and the full initialized Record extent; metadata access
    // is open and published records are permanent with immutable markers.
    if unsafe { (*p).marker } != RECORD_MARKER {
        os::fatal("invalid type metadata record")
    }
    p
}
pub fn slot_pointer(address: usize, slots: usize, index: usize) -> *mut u32 {
    if slots > 256 || index >= slots {
        os::fatal("invalid type slot index")
    }
    pool_range(address, slot_bytes(slots));
    // Construct only a raw pointer here; alignment, extent and index are checked.
    os::pointer::<u32>(address + index * core::mem::size_of::<u32>())
}
/// Return a permanent canonical-text extent including its NUL terminator.
///
/// # Safety
/// Metadata access must be open. `handle` must be zero or identify a permanent
/// interned record. The returned pointer must not be used outside an allocator
/// metadata-access scope.
pub unsafe fn canonical(handle: usize) -> (*const u8, usize) {
    if handle == 0 {
        return (c"unknown".as_ptr().cast(), 8);
    }
    // SAFETY: record() checks this permanent Record and its immutable text layout; the returned
    // pointer remains valid and the stored text extent is checked against the pool high-
    // water limit.
    let r = unsafe { &*record(handle) };
    if r.text_len == 0
        || r.text_len > TEXT_MAX + 1
        || r.descriptor.canonical_type.expose_provenance()
            != handle + core::mem::size_of::<Record>()
    {
        os::fatal("invalid type text metadata")
    }
    // Text starts at an eight-byte aligned record boundary.
    pool_range(r.descriptor.canonical_type.expose_provenance(), r.text_len);
    (r.descriptor.canonical_type.cast(), r.text_len)
}
#[allow(
    clippy::little_endian_bytes,
    reason = "Digest words use an explicit byte order only to select a private bucket."
)]
fn identity_bucket(identity: [u8; 32], version: u32) -> usize {
    // Noncryptographic bucket selection only. Every candidate still compares
    // the complete identity, entry version, flags and layout under the pool lock.
    let mut hash = 0x9e37_79b9_7f4a_7c15u64 ^ u64::from(version);
    for &word in identity.as_chunks::<8>().0 {
        hash = (hash.rotate_left(9) ^ u64::from_le_bytes(word)).wrapping_mul(0x0100_0000_01b3);
    }
    // Fold high digest bits back into the masked bucket, using the same
    // avalanche constants as the allowance registry's noncryptographic table.
    hash ^= hash >> 30;
    hash = hash.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash ^= hash >> 27;
    hash = hash.wrapping_mul(0x94d0_49bb_1331_11eb);
    usize::try_from(hash ^ (hash >> 31)).unwrap_or_else(|_| os::fatal("unsupported hash width"))
        & (BUCKETS - 1)
}
/// # Safety
/// Metadata access must be open in initialized `s`. A non-null `p` must be a
/// readable descriptor whose non-null canonical text is readable through its
/// bounded NUL terminator. No foreign pointer or mutable descriptor borrow is retained.
pub unsafe fn intern(s: &state::State, p: *const Descriptor, version: u32) -> Option<usize> {
    // Generic storage has no descriptor or entry version to intern. Typed
    // unknown entries still take the versioned path and retain their identity.
    if p.is_null() && version == 0 {
        return Some(0);
    }
    // SAFETY: the caller supplies the same readable descriptor/text contract
    // with metadata open; the generic fast path retains no foreign pointer.
    unsafe { intern_descriptor(s, p, version) }
}
/// # Safety
/// The same initialized-state, metadata-access and readable foreign
/// descriptor/text obligations as `intern` apply for this entire call.
#[inline(never)]
unsafe fn intern_descriptor(s: &state::State, p: *const Descriptor, version: u32) -> Option<usize> {
    // SAFETY: The foreign descriptor/text contract supplies readable bounded NUL-terminated
    // input. The pool lock protects traversal/allocation; new aligned committed extents
    // are disjoint from caller storage and initialized fully before publication.
    let mut input = unsafe { read(p) };
    if input.flags & TYPED_ALLOC_KNOWN == 0 {
        if version == 0 {
            return Some(0);
        }
        // Unknown descriptors historically ignore caller text. Keep their
        // canonical value stable while retaining the independent entry tag.
        input = unknown();
    }
    let bucket = identity_bucket(input.identity, version);
    let mut pool = s.types.lock();
    let mut at = pool.buckets[bucket];
    let mut traversed = 0;
    while at != 0 {
        if traversed >= pool.used / core::mem::size_of::<Record>() {
            os::fatal("cyclic type metadata list");
        }
        traversed += 1;
        // SAFETY: The foreign descriptor/text contract supplies readable bounded NUL-terminated
        // input. The pool lock protects traversal/allocation; new aligned committed
        // extents are disjoint from caller storage and initialized fully before
        // publication.
        let r = unsafe { &*record(at) };
        if r.allocation_version == version
            && r.descriptor.identity == input.identity
            && (r.descriptor.flags & TYPED_ALLOC_KNOWN) == (input.flags & TYPED_ALLOC_KNOWN)
        {
            if r.descriptor.flags != input.flags
                || r.descriptor.object_size != input.object_size
                || r.descriptor.object_alignment != input.object_alignment
            {
                os::fatal("conflicting type descriptor layout");
            }
            return Some(at);
        }
        at = r.next;
    }
    let mut len = 0;
    if !input.canonical_type.is_null() {
        os::check_range(input.canonical_type.expose_provenance(), TEXT_MAX + 1);
        loop {
            if len > TEXT_MAX {
                os::fatal("type text exceeds metadata contract")
            }
            // SAFETY: the descriptor contract supplies readable NUL-terminated
            // text; the offset is bounded before constructing this pointer.
            if unsafe { *input.canonical_type.add(len) } == 0 {
                break;
            }
            len += 1;
        }
    }
    let at = pool.allocate(core::mem::size_of::<Record>().checked_add(len + 1)?)?;
    let text = at + core::mem::size_of::<Record>();
    if len != 0 {
        os::check_copy(input.canonical_type.expose_provenance(), text, len);
    }
    // SAFETY: The foreign descriptor/text contract supplies readable bounded NUL-terminated
    // input. The pool lock protects traversal/allocation; new aligned committed extents
    // are disjoint from caller storage and initialized fully before publication.
    unsafe {
        if len != 0 {
            core::ptr::copy_nonoverlapping(input.canonical_type.cast::<u8>(), os::ptr(text), len);
        }
        os::ptr(text + len).write(0);
    }
    let mut owned = input;
    owned.canonical_type = os::ptr(text).cast();
    // SAFETY: The foreign descriptor/text contract supplies readable bounded NUL-terminated
    // input. The pool lock protects traversal/allocation; new aligned committed extents
    // are disjoint from caller storage and initialized fully before publication.
    unsafe {
        os::pointer::<Record>(at).write(Record {
            marker: RECORD_MARKER,
            allocation_version: version,
            descriptor: owned,
            text_len: len + 1,
            next: pool.buckets[bucket],
            domain: AtomicUsize::new(0),
            access_assurances: AtomicU32::new(0),
            slab_arenas: [const { AtomicU32::new(0) }; g::ARENAS + 1],
        });
    }
    pool.buckets[bucket] = at;
    Some(at)
}
/// Return the permanent allocation-domain selector for a known record.
///
/// # Safety
/// Metadata access must be open and `handle` must identify a nonzero permanent
/// interned record.
pub unsafe fn domain(handle: usize) -> &'static AtomicUsize {
    // SAFETY: record() validates this permanent Record while metadata access is open; its atomic
    // domain field remains live for the allocator lifetime.
    unsafe { &(*record(handle)).domain }
}
/// # Safety
/// Metadata access must be open and `handle` must identify a permanent interned
/// record. The returned atomic is interior-mutable and never deallocated.
unsafe fn access_state(handle: usize) -> &'static AtomicU32 {
    // SAFETY: record validates the permanent Record's extent, alignment and
    // marker. Only this atomic field is mutated through the shared reference.
    unsafe { &(*record(handle)).access_assurances }
}
/// # Safety
/// Metadata access must be open and `handle` must identify a known permanent
/// record. A claim covers all generations and aliases of that exact record.
pub unsafe fn register_access_assurances(handle: usize, mask: u32) -> Result<(), i32> {
    // SAFETY: The caller supplies the live permanent record with metadata
    // access open; atomic registration does not borrow mutable record fields.
    access_policy::register(unsafe { access_state(handle) }, mask)
}
/// # Safety
/// Metadata access must be open. A nonzero handle identifies a permanent record
/// recovered from a held allocation or returned by interning.
pub unsafe fn access_assurances(handle: usize) -> u32 {
    if handle == 0 {
        return 0;
    }
    // SAFETY: The validated permanent record remains live, and its atomic can
    // be read while metadata access is open without taking another lock.
    access_policy::selected(unsafe { access_state(handle) })
}
/// Immutable original-record claims reused within one allocation operation.
#[derive(Clone, Copy)]
pub struct AllocationAssurances(u32);
impl AllocationAssurances {
    pub fn compiler_managed(self) -> bool {
        !access_policy::uncounted(self.0) && crate::runtime::compiler_managed()
    }
    pub fn write_after_free_check_required(self, rng: &mut crate::random::Random) -> bool {
        // Process policy is dynamic: only the permanent type mask is cached.
        crate::runtime::trusted_checks_forced()
            || access_policy::write_after_free_check_required(self.0, rng)
    }
}
/// # Safety
/// Metadata access must be open. `handle` is zero or the original permanent
/// record of the exclusively locked allocation/slab, frozen before routing.
/// Reuse the result only within this allocation operation, not for another type.
pub unsafe fn allocation_assurances(handle: usize) -> AllocationAssurances {
    // SAFETY: the original OS-mapped record is retained with metadata open;
    // access_assurances validates its bounds, alignment and marker on this read.
    AllocationAssurances(unsafe { access_assurances(handle) })
}
/// # Safety
/// Metadata access must be open. A nonzero handle must be the original
/// permanent record recovered from the currently locked allocation or slab.
/// Its assurance selection must have been frozen before allocation routing.
pub unsafe fn active_canary_required(handle: usize, rng: &mut crate::random::Random) -> bool {
    // The privileged opt-out restores diagnostics, never a missing count history.
    crate::runtime::trusted_checks_forced()
        // SAFETY: The record lives in OS-mapped metadata, not a safe Rust-owned
        // container. The caller recovers its original permanent handle with
        // metadata open; access_assurances validates that mapped record's
        // alignment, bounds and marker. Zero denotes ordinary untyped storage.
        || access_policy::active_canary_required(unsafe { access_assurances(handle) }, rng)
}
/// # Safety
/// Metadata must be open and `handle` must be zero or the original permanent
/// record recovered from the currently locked allocation.
pub unsafe fn padding_check_required(handle: usize) -> bool {
    crate::runtime::trusted_checks_forced()
        // SAFETY: the allocation lock retains this original permanent record;
        // access_assurances validates its mapped extent and marker.
        || access_policy::padding_check_required(unsafe { access_assurances(handle) })
}
/// # Safety
/// Metadata must be open; `handle` is zero or the original permanent record
/// of an allocation being initialized under its allocation lock.
pub unsafe fn compiler_managed(handle: usize) -> bool {
    // SAFETY: OS-mapped records require this existing validated-handle boundary;
    // the caller retains the permanent record with metadata access open.
    AllocationAssurances(unsafe { access_assurances(handle) }).compiler_managed()
}
/// # Safety
/// Metadata access is open; handle is zero or the allocation's original
/// permanent record, retained by its owning lock through this operation.
pub unsafe fn uncounted(handle: usize) -> bool {
    // SAFETY: the existing mapped-record boundary validates the original handle;
    // immutable lifetime selection cannot appear after allocation routing.
    access_policy::uncounted(unsafe { access_assurances(handle) })
}
/// # Safety
/// Metadata must be open; the owning allocation lock retains the original
/// permanent handle. A covered or uncounted allocation cannot issue bypass tokens.
pub unsafe fn check_allowance(handle: usize) {
    // SAFETY: the original record is retained with metadata access open;
    // access_assurances checks the mapped record before reading its atomic.
    let mask = unsafe { access_assurances(handle) };
    if access_policy::covered(mask) || access_policy::uncounted(mask) {
        os::fatal("refcount allowance contradicts compiler access assurances");
    }
}
/// # Safety
/// Metadata is open and the caller holds the queried allocation by an owner
/// or counted reference. `handle` is its original permanent record.
pub unsafe fn check_query(expected: Expected, handle: usize) {
    // SAFETY: the caller retains this permanent original record and supplies
    // a validated scalar descriptor copy. No payload pointer is accessed here.
    unsafe { check_operation(expected, handle, b"query") };
}
/// # Safety
/// Metadata access must be open. A nonzero `handle` must name a permanent
/// interned record; its domain is selected once from zero and never reset.
pub unsafe fn allocation_domain(handle: usize) -> usize {
    if handle == 0 {
        return 1;
    }
    // SAFETY: record validates the permanent Record's complete extent and
    // marker with metadata access open. Both fields are interior-mutable
    // atomics; the shared borrow never exposes ordinary mutable state.
    let record = unsafe { &*record(handle) };
    // All native allocation paths select a domain before obtaining storage.
    access_policy::start(&record.access_assurances);
    let cell = &record.domain;
    // A selected ordinary/private domain never changes. Avoid an exclusive
    // cache-line transaction on every later typed allocation. Zero still races
    // the original CAS against explicit isolation, preserving the first choice.
    let selected = cell.load(Ordering::Acquire);
    if selected != 0 {
        return selected;
    }
    match cell.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => 1,
        Err(value) => value,
    }
}
/// Obtain or initialize a permanent per-type slab bin.
///
/// # Safety
/// Hold the owning class lock with metadata access open. `handle` must identify
/// a nonzero permanent record; `arena` and `class` must describe this owner,
/// `owner` must be its stable class identity, and `previous` must be the current
/// head of that owner's type-bin chain.
pub unsafe fn slab_bin(
    s: &state::State,
    handle: usize,
    arena: usize,
    class: usize,
    owner: usize,
    previous: usize,
) -> Option<(usize, bool)> {
    if class >= g::CLASSES || arena > g::ARENAS {
        os::fatal("invalid type class index");
    }
    // SAFETY: intern supplied a permanent record and arena is bounded. Only
    // atomics change after record publication, under the pool/class lock order.
    let row = unsafe { &(*record(handle)).slab_arenas[arena] };
    let mut encoded = row.load(Ordering::Acquire);
    if encoded == 0 {
        // Different class locks may initialize the same arena row. Recheck
        // under the pool lock; publish exactly one fully initialized row.
        let mut pool = s.types.lock();
        encoded = row.load(Ordering::Acquire);
        if encoded == 0 {
            let bytes = core::mem::size_of::<ArenaBins>();
            let address = pool.allocate(bytes)?;
            // SAFETY: the pool owns a fresh aligned, committed extent. No row
            // reader can reach it before the following Release publication.
            unsafe {
                os::pointer::<ArenaBins>(address).write(ArenaBins {
                    classes: [const { AtomicU32::new(0) }; g::CLASSES],
                });
            }
            encoded = encode_pool(address, bytes);
            row.store(encoded, Ordering::Release);
        }
    }
    let address = decode_pool(encoded, core::mem::size_of::<ArenaBins>());
    // SAFETY: Acquire publication initialized this permanent, checked row;
    // class is bounded, and each atomic bin belongs to one arena/class lock.
    let cell = unsafe { &(*os::pointer::<ArenaBins>(address)).classes[class] };
    let encoded = cell.load(Ordering::Acquire);
    if encoded != 0 {
        let address = decode_pool(encoded, core::mem::size_of::<SlabBin>());
        let p = slab_bin_pointer(address);
        // SAFETY: the bin extent is checked, Release publication initialized it,
        // and its immutable owner identifies the unique protecting class lock.
        if unsafe { (*p).owner } != owner {
            os::fatal("type routed to a different slab class");
        }
        return Some((address, false));
    }
    let mut pool = s.types.lock();
    let address = pool.allocate(core::mem::size_of::<SlabBin>())?;
    // SAFETY: the pool owns a fresh aligned committed extent; the class lock
    // excludes another initializer for this type/class. No bin is visible yet.
    unsafe {
        os::pointer::<SlabBin>(address).write(SlabBin {
            owner,
            lists: Lists::EMPTY,
            next: previous,
        });
    }
    cell.store(
        encode_pool(address, core::mem::size_of::<SlabBin>()),
        Ordering::Release,
    );
    Some((address, true))
}
pub fn slab_bin_pointer(address: usize) -> *mut SlabBin {
    pool_range(address, core::mem::size_of::<SlabBin>());
    os::pointer(address)
}
/// Check the recorded identity and entry version for a free operation.
///
/// # Safety
/// Metadata access must be open while the owning allocation lock retains
/// `actual`, which must be zero or its original permanent record. `expected`
/// must contain only a validated scalar descriptor copy.
pub unsafe fn check(expected: Expected, actual: usize) {
    // SAFETY: The allocation lock retains its recorded permanent type handle and metadata access
    // is open; check_operation validates record extents before reading identity/version.
    unsafe { check_operation(expected, actual, b"free") };
}
/// Check the recorded identity and entry version for a resize operation.
///
/// # Safety
/// Metadata access must be open while the owning allocation lock retains
/// `actual`, which must be zero or its original permanent record. `expected`
/// must contain only a validated scalar descriptor copy.
pub unsafe fn check_realloc(expected: Expected, actual: usize) {
    // SAFETY: The allocation lock retains its recorded permanent type handle and metadata access
    // is open; check_operation validates record extents before reading identity/version.
    unsafe { check_operation(expected, actual, b"realloc") };
}
/// Check the recorded identity and entry version for a reference operation.
///
/// # Safety
/// Metadata access must be open while the owning allocation lock retains
/// `actual`, which must be zero or its original permanent record. The caller
/// must own the lifetime required by the requested increment or decrement;
/// `expected` contains only a validated scalar descriptor copy.
pub unsafe fn check_reference(expected: Expected, actual: usize, increment: bool, interior: bool) {
    let operation: &[u8] = if increment {
        b"refcount_inc"
    } else {
        b"refcount_dec"
    };
    let reference = if interior {
        ReferencePointer::Interior
    } else {
        ReferencePointer::Base
    };
    // SAFETY: the same permanent-record and metadata-access contract applies.
    unsafe { check_operation_inner(expected, actual, operation, Some(reference)) };
}

#[derive(Clone, Copy)]
enum ReferencePointer {
    Base,
    Interior,
}

/// Check one non-reference allocator operation against its recorded type.
///
/// # Safety
/// Metadata access must be open while the owning allocation lock retains
/// `actual`, which is zero or its original permanent record. `expected` is a
/// validated scalar copy and `operation` remains readable for diagnostics.
unsafe fn check_operation(expected: Expected, actual: usize, operation: &[u8]) {
    // SAFETY: the caller retains the permanent record with metadata access open.
    unsafe { check_operation_inner(expected, actual, operation, None) };
}
/// # Safety
/// Metadata access must remain open while the owning allocation lock retains
/// the nonzero permanent `actual` record. `expected` is an already validated
/// scalar descriptor copy; record version/identity fields never mutate.
unsafe fn check_operation_inner(
    mut expected: Expected,
    actual: usize,
    operation: &[u8],
    reference: Option<ReferencePointer>,
) {
    // A published record's version/descriptor never change. Validate its pool
    // extent and marker once, then retain the immutable record through both
    // version and identity checking in this metadata-access scope.
    let actual_record = if actual == 0 {
        None
    } else {
        // SAFETY: the owning allocation lock retains this permanent record;
        // metadata is open and record() checks its full extent and marker.
        Some(unsafe { &*record(actual) })
    };
    let mask = actual_record.map_or(0, |record| {
        access_policy::selected(&record.access_assurances)
    });
    if reference.is_some() && access_policy::uncounted(mask) {
        os::fatal("refcount operation on compiler-assured lifetime");
    }
    let covered = access_policy::covered(mask);
    if covered {
        if expected.version == 0 || !expected.identity.is_some_and(|identity| identity.known) {
            os::fatal("usage coverage requires a known typed allocator operation");
        }
        expected.strict = true;
    }
    let actual_version = actual_record.map_or(0, |record| record.allocation_version);
    if expected.version != actual_version
        && (expected.strict || (expected.version != 0 && actual_version != 0))
    {
        os::diagnostic(b"[irralloc] fatal allocator error: ");
        os::diagnostic(operation);
        os::diagnostic(b" type mismatch: allocation API version mismatch\n");
        os::abort_now();
    }
    let Some(expected) = expected.identity else {
        return;
    };
    let recorded = actual_record.map_or(
        Identity {
            known: false,
            digest: [0; 32],
        },
        |record| Identity {
            known: record.descriptor.flags & TYPED_ALLOC_KNOWN != 0,
            digest: record.descriptor.identity,
        },
    );
    if expected == recorded {
        return;
    }
    // SAFETY: metadata access and the allocation lock retain the record;
    // the pool lock serializes explicit, directed registrations. No transitive
    // closure, name matching or layout inference is performed.
    if unsafe { state::get().types.lock().allows(recorded, expected) } {
        return;
    }
    let tolerated = !covered
        && reference.is_some()
        && crate::config::TOLERATE_REFCOUNT_TYPE_MISMATCH
        && !crate::config::WARNINGS_ARE_ERRORS;
    if tolerated
        && matches!(reference, Some(ReferencePointer::Interior))
        && crate::runtime::quiet_interior()
    {
        return;
    }
    os::diagnostic(if tolerated {
        b"[irralloc] warning: "
    } else {
        b"[irralloc] fatal allocator error: "
    });
    os::diagnostic(operation);
    let mismatch: &[u8] = match reference {
        Some(ReferencePointer::Interior) => {
            b" type mismatch: interior reference type does not match containing allocation type; expected="
        }
        Some(ReferencePointer::Base) => {
            b" type mismatch: incompatible typed reference; possible strict-aliasing violation; expected="
        }
        None => b" type mismatch expected=",
    };
    os::diagnostic(mismatch);
    emit(expected.digest);
    os::diagnostic(b" recorded=");
    emit(recorded.digest);
    os::diagnostic(b"\n");
    if !tolerated {
        os::abort_now();
    }
}
fn emit(digest: [u8; 32]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = [0u8; 64];
    for (i, b) in digest.iter().enumerate() {
        out[2 * i] = HEX[usize::from(b >> 4)];
        out[2 * i + 1] = HEX[usize::from(b & 15)];
    }
    os::diagnostic(&out);
}

pub fn metadata_range(address: usize, bytes: usize) {
    pool_range(address, bytes);
}
