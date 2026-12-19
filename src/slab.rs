//! Slab state machine. All metadata in a class is accessed under its mutex.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Compiled geometry bounds slots to 256 and slab bytes to u32; metadata indices, list links, quarantine addresses and committed extents are validated before raw access."
)]
use crate::{
    config as c, geometry as g, os, random::Random, references::References, state::State, types,
};
pub struct Slab {
    used: [u64; 4],
    quarantined: [u64; 4],
    resizing: [u64; 4],
    // Preserve each allocation's initial ownership model without allocating
    // a reference-count array. The model can change only when a slot is reused.
    compiler_owned: [u64; 4],
    dirty: [u64; 4],
    // Reclaimed slots carry inactive canaries; untouched/purged slots are zero.
    canaried: [u64; 4],
    privileged: [u64; 4],
    privileged_seen: bool,
    retiring: bool,
    // Tracks backing already discarded by trim during this quarantine stay.
    quarantine_purged: bool,
    next: usize,
    prev: usize,
    count: usize,
    canary_nonce: u64,
    // Assigned once, never cleared when the slab is emptied or purged.
    type_handle: usize,
    bin: usize,
    reference_slots: usize,
    reusable_epoch: usize,
    kind: usize,
}
#[derive(Clone, Copy)]
struct Padding {
    logical: u16,
    retained: u16,
}
// An operation-local result, never stored in shared metadata. A zero proof
// covers only the usable payload checked/cleared by this allocation while its
// class lock is held, before publication; a skipped lottery scan supplies none.
struct TakenSlot {
    base: usize,
    slot: usize,
    zeroed: bool,
}
const fn nonce_bytes(class: usize) -> usize {
    if class == 0 || c::CANARY == 0 {
        0
    } else {
        g::SLOTS[class] * core::mem::size_of::<u64>()
    }
}
/// Protected metadata stores optional allocation nonces, then padding pairs.
pub const fn metadata_size(class: usize) -> usize {
    let alignment = core::mem::align_of::<Slab>();
    (core::mem::size_of::<Slab>()
        + nonce_bytes(class)
        + g::SLOTS[class] * core::mem::size_of::<Padding>()
        + alignment
        - 1)
        & !(alignment - 1)
}
pub const fn metadata_bytes(region_size: usize, class: usize) -> usize {
    let size = if class == 0 { 16 } else { g::SIZES[class] };
    let slab_bytes = (size * g::SLOTS[class] + os::PAGE - 1) & !(os::PAGE - 1);
    (region_size / slab_bytes * metadata_size(class) + os::PAGE - 1) & !(os::PAGE - 1)
}
pub struct Lists {
    partial: usize,
    partial_count: usize,
    empty: usize,
    free_head: usize,
    free_tail: usize,
}
impl Lists {
    pub const EMPTY: Self = Self {
        partial: 0,
        partial_count: 0,
        empty: 0,
        free_head: 0,
        free_tail: 0,
    };
}
#[allow(
    clippy::struct_field_names,
    reason = "class is the size-class index, distinct from the Class state object."
)]
pub struct Class {
    pub start: usize,
    pub region_size: usize,
    pub metadata: usize,
    pub committed: usize,
    pub created: usize,
    unguarded: usize,
    pub size: usize,
    pub slots: usize,
    pub slab_size: usize,
    // Fixed class geometry; committed metadata bytes remain checked separately.
    max_slabs: usize,
    pub class: usize,
    bin_row: usize,
    cache_allowed: bool,
    canary_cache: crate::canary_cache::Cache,
    size_divisor: g::Divider32,
    slab_divisor: g::Divider64,
    lists: Lists,
    bins: usize,
    empty_bytes: usize,
    free_random: [usize; c::FREE_SLABS_QUARANTINE_RANDOM_LENGTH],
    free_random_length: usize,
    random: [usize; c::QUARANTINE_MAX_RANDOM],
    queue: [usize; c::QUARANTINE_MAX_QUEUE],
    queue_index: usize,
    // Fixed size-class scaling; slot/address bounds remain checked on use.
    random_length: usize,
    queue_length: usize,
    epoch: usize,
    retiring_quarantine: bool,
    pub rng: Random,
    pub allocated: usize,
    pub slab_allocated: usize,
    pub nmalloc: u64,
    pub ndalloc: u64,
}
#[derive(Clone, Copy)]
pub struct Object {
    pub class: usize,
    pub slab: usize,
    pub slot: usize,
    pub base: usize,
    pub usable: usize,
    pub requested: usize,
    pub retained: usize,
    pub type_handle: usize,
}
/// A lookup's immutable object and reference state, valid only while the same
/// class lock remains held without an intervening ownership/reference change.
/// Private fields prevent callers from constructing an unchecked snapshot.
pub struct Located {
    object: Object,
    references: References,
}
impl core::ops::Deref for Located {
    type Target = Object;
    fn deref(&self) -> &Object {
        &self.object
    }
}
impl Class {
    pub const fn capacity(&self) -> usize {
        if self.class == 0 {
            0
        } else {
            self.size - c::CANARY
        }
    }
    const fn cache_key(&self, m: &Slab, slab: usize) -> crate::canary_cache::SlabKey {
        crate::canary_cache::SlabKey {
            base: self.address(slab),
            type_handle: m.type_handle,
            generation: m.canary_nonce,
        }
    }
    /// # Safety
    /// Hold this class lock with metadata open. The committed slab, slot and
    /// base must match `m`. Its allocation nonce must be initialized, and any
    /// cached state must have been refreshed with that nonce before publication.
    unsafe fn slot_canary(
        &self,
        m: &Slab,
        slab: usize,
        slot: usize,
        base: usize,
        active: bool,
    ) -> u64 {
        if self.cache_allowed
            && let Some(tag) = self
                .canary_cache
                .get(slab, self.cache_key(m, slab), slot, active)
        {
            return tag;
        }
        // SAFETY: the class lock retains this initialized slot's protected
        // nonce. The helper bounds the committed stride and aligned u64 entry;
        // mmap metadata has no safe Rust owner through which it can be read.
        let nonce = unsafe { self.nonce(slab, slot).read() };
        crate::state::get()
            .canaries
            .value(base, m.type_handle, nonce, active)
    }
    /// # Safety
    /// Hold this class lock with metadata open. `m`, `slot` and `base` must
    /// identify an exclusively reclaimed slot in an accessible slab mapping.
    unsafe fn check_inactive(&self, m: &Slab, slab: usize, slot: usize, base: usize) {
        if self.class == 0 || c::CANARY == 0 {
            return;
        }
        let expected = if m.canaried[slot / 64] & (1u64 << (slot % 64)) == 0 {
            0
        } else {
            // SAFETY: the reclaimed slot retains its last allocation nonce
            // and cached state until its old inactive tag passes validation.
            unsafe { self.slot_canary(m, slab, slot, base, false) }
        };
        // SAFETY: the caller exclusively owns this unused/quarantined slot;
        // class geometry keeps the unaligned read inside its accessible extent.
        if unsafe { os::pointer::<u64>(base + self.size - c::CANARY).read_unaligned() } != expected
        {
            os::fatal("inactive canary corrupted; detected write after free");
        }
    }
    /// Install the inactive state after final slot release.
    ///
    /// # Safety
    /// Hold this class lock with metadata open and final ownership of the
    /// validated nonzero-class, canaried `object`. `m` must be its original
    /// committed slab. The slot and trailing canary must be accessible, with
    /// destructive retirement reopened and every held payload borrow ended.
    unsafe fn install_inactive(&mut self, m: &mut Slab, object: Object) {
        // SAFETY: final release retains this exact slot and initialized nonce
        // under the class lock. A state miss derives the current inactive tag.
        let inactive = unsafe { self.slot_canary(m, object.slab, object.slot, object.base, false) };
        if self.cache_allowed {
            self.canary_cache.remember_inactive(
                object.slab,
                self.cache_key(m, object.slab),
                object.slot,
                inactive,
            );
        }
        // SAFETY: the caller established accessible backing through the whole
        // checked slot, including its reserved trailing canary. No user borrow
        // remains; only allocator operations write this tag under this lock.
        unsafe { os::pointer::<u64>(object.base + object.usable).write_unaligned(inactive) };
        m.canaried[object.slot / 64] |= 1u64 << (object.slot % 64);
    }
    /// Check the two immediate occupied neighbors before ending an owner or
    /// final counted reference. Never cross this slab's slot boundaries.
    ///
    /// # Safety
    /// Hold this class lock with metadata open. `object` must come from a
    /// current lookup in this live slab, with no intervening unlock or slot
    /// transition. Applications may access live payloads concurrently, but
    /// their reserved canary bytes belong exclusively to the allocator.
    unsafe fn check_adjacent(&mut self, object: Object) {
        if self.class == 0 || c::CANARY == 0 || self.slots == 1 {
            return;
        }
        // One independent lottery selects both eligible neighbors. Privileged
        // mode overrides both ordinary build settings, including rate zero.
        // Always/forced checks and rate one consume no sampling randomness.
        if !c::ADJACENT_CANARY_ALWAYS
            && !crate::runtime::privileged()
            && (c::ADJACENT_CANARY_SAMPLE_RATE == 0
                || self.rng.uniform(c::ADJACENT_CANARY_SAMPLE_RATE) != 0)
        {
            return;
        }
        // SAFETY: the lookup checked the committed metadata extent and live
        // slab kind. This uninterrupted class lock stabilizes every slot bit,
        // reference entry, canary and mapping transition in that slab.
        let m = unsafe { &*self.meta(object.slab) };
        for slot in object.slot.saturating_sub(1)..(object.slot + 2).min(self.slots) {
            let bit = 1u64 << (slot % 64);
            if slot == object.slot || m.used[slot / 64] & bit == 0 {
                // Unused slots can have protected pages in retiring slabs.
                continue;
            }
            // SAFETY: this occupied slot's optional reference array is still
            // attached. The helper checks its full pool extent and slot index.
            if unsafe { self.references(m, slot) }.cleared() {
                // Destructive retirement may protect/purge this slot's pages.
                continue;
            }
            let base = self.address(object.slab) + slot * self.size;
            let active = m.quarantined[slot / 64] & bit == 0;
            let expected = if !active && m.canaried[slot / 64] & bit == 0 {
                0
            } else {
                // SAFETY: the occupied neighbor retains its initialized
                // nonce and current cached state under this same class lock.
                unsafe { self.slot_canary(m, object.slab, slot, base, active) }
            };
            // SAFETY: the occupied, uncleared neighbor retains accessible
            // backing. Geometry bounds this possibly unaligned u64 to its
            // trailing reserved canary, disjoint from application payload.
            // Only allocator operations write it, under this same class lock;
            // no reference to user payload is formed or retained.
            if unsafe { os::pointer::<u64>(base + self.size - c::CANARY).read_unaligned() }
                != expected
            {
                os::fatal("adjacent slot canary corrupted");
            }
        }
    }
    const fn independent_pages(&self, object: Object) -> bool {
        object.base.is_multiple_of(os::PAGE) && self.size.is_multiple_of(os::PAGE)
    }
    fn lists(&mut self, bin: usize) -> &mut Lists {
        if bin == 0 {
            return &mut self.lists;
        }
        let p = types::slab_bin_pointer(bin);
        // SAFETY: the permanent bin is pool-bounded. Its immutable owner must
        // name this class; the caller's class lock then excludes all mutation.
        unsafe {
            if (*p).owner != self.start {
                os::fatal("invalid slab type list owner");
            }
            &mut (*p).lists
        }
    }
    pub fn initialize(
        &mut self,
        class: usize,
        bin_row: usize,
        start: usize,
        metadata: usize,
        region_size: usize,
        source: &mut Random,
    ) {
        if class >= g::CLASSES || bin_row > g::ARENAS {
            os::fatal("invalid class placement coordinates");
        }
        self.class = class;
        self.bin_row = bin_row;
        self.start = start;
        self.region_size = region_size;
        self.metadata = metadata;
        self.size = g::SIZES[class].max(16);
        // Private domains and larger classes always derive tags directly.
        self.cache_allowed = c::CANARY_CACHE
            && c::CANARY != 0
            && bin_row < g::ARENAS
            && class != 0
            && self.size <= 512;
        self.slots = g::SLOTS[class];
        if self.cache_allowed {
            self.canary_cache.initialize(self.slots);
        }
        self.slab_size =
            os::page(self.size * self.slots).unwrap_or_else(|| os::fatal("invalid slab geometry"));
        self.max_slabs = self.region_size / self.slab_size;
        self.random_length = self.quarantine_length(c::SLAB_QUARANTINE_RANDOM_LENGTH);
        self.queue_length = self.queue_length();
        self.free_random_length = c::FREE_SLABS_QUARANTINE_RANDOM_LENGTH;
        if bin_row == g::ARENAS {
            // At most one guard follows each fresh usable slab. In a
            // private class all usable slabs belong to the same type. Leave
            // room for a slot beyond the combined retention of both stages,
            // even when every protected empty slab holds no reusable slots.
            let slots = self.max_slabs.div_ceil(2) * self.slots;
            let retained = slots.saturating_sub(1);
            self.random_length = self.random_length.min(retained);
            self.queue_length = self.queue_length.min(retained - self.random_length);
            let remaining = retained - self.random_length - self.queue_length;
            self.free_random_length = self.free_random_length.min(remaining / self.slots);
        }
        if self.random_length > self.random.len() || self.queue_length > self.queue.len() {
            os::fatal("invalid slab quarantine lengths");
        }
        self.size_divisor = g::Divider32::new(
            u32::try_from(self.size).unwrap_or_else(|_| os::fatal("invalid slab size width")),
        );
        self.slab_divisor = g::Divider64::new(
            u64::try_from(self.slab_size).unwrap_or_else(|_| os::fatal("invalid slab size width")),
        );
        self.rng.derive(source);
        self.unguarded = self.rng.uniform(c::GUARD_SLABS_INTERVAL) + 1;
    }
    fn meta(&self, index: usize) -> *mut Slab {
        if self.slab_size == 0
            || index >= self.max_slabs
            || index
                .checked_add(1)
                .and_then(|n| n.checked_mul(metadata_size(self.class)))
                .is_none_or(|bytes| bytes > self.committed)
        {
            os::fatal("invalid slab metadata index")
        }
        let address = self
            .metadata
            .checked_add(index * metadata_size(self.class))
            .unwrap_or_else(|| os::fatal("slab metadata address overflow"));
        os::pointer::<Slab>(address)
    }
    /// # Safety
    /// Hold this class lock with metadata access open. The slab must be
    /// created and committed, and no reference may overlap the selected pair.
    unsafe fn padding(&self, index: usize, slot: usize) -> *mut Padding {
        if slot >= self.slots {
            os::fatal("invalid padding metadata slot");
        }
        let metadata = self.meta(index).expose_provenance();
        os::pointer::<Padding>(
            metadata
                + core::mem::size_of::<Slab>()
                + nonce_bytes(self.class)
                + slot * core::mem::size_of::<Padding>(),
        )
    }
    fn nonce(&self, index: usize, slot: usize) -> *mut u64 {
        if nonce_bytes(self.class) == 0 || slot >= self.slots {
            os::fatal("invalid canary nonce slot");
        }
        // Slab contains u64 fields, so its size/stride and this immediately
        // following array have at least u64 alignment. meta bounds the entire
        // committed stride; raw access still needs the caller's lock and scope.
        let metadata = self.meta(index).expose_provenance();
        os::pointer::<u64>(
            metadata + core::mem::size_of::<Slab>() + slot * core::mem::size_of::<u64>(),
        )
    }
    const fn address(&self, index: usize) -> usize {
        self.start + index * self.slab_size
    }
    fn quarantine_length(&self, multiplier: usize) -> usize {
        multiplier
            << (c::MAX_SHIFT
                - usize::try_from(usize::BITS - 1 - self.size.leading_zeros())
                    .unwrap_or_else(|_| os::fatal("invalid slab size logarithm")))
    }
    #[allow(
        clippy::unnecessary_min_or_max,
        reason = "A zero configured minimum intentionally leaves the scaled FIFO unchanged."
    )]
    fn queue_length(&self) -> usize {
        if c::SLAB_QUARANTINE_QUEUE_LENGTH == 0 {
            0
        } else {
            self.quarantine_length(c::SLAB_QUARANTINE_QUEUE_LENGTH)
                .max(c::SLAB_QUARANTINE_MIN_LENGTH)
        }
    }
    /// # Safety
    /// Hold this class lock with metadata open. `m` must be the metadata
    /// of the same already validated live slab, and `slot` its
    /// checked slot index. Attached-array pool/slot bounds are checked on read.
    unsafe fn references(&self, m: &Slab, slot: usize) -> References {
        // SAFETY: the owning class lock retains the original permanent slab
        // record with metadata open. No safe record reference owns this mapping.
        if unsafe { types::uncounted(m.type_handle) } {
            if m.reference_slots != 0 || m.compiler_owned[slot / 64] & (1u64 << (slot % 64)) != 0 {
                os::fatal("invalid compiler-assured reference state");
            }
            return References::ZERO;
        }

        if m.reference_slots != 0 {
            // SAFETY: lookup validated the slab and slot under this same lock.
            // slot_pointer additionally checks the entire array's pool extent,
            // alignment and slot bound before this aligned entry read.
            let bits = unsafe { types::slot_pointer(m.reference_slots, self.slots, slot).read() };
            if bits != 0 {
                return References::from_bits(bits);
            }
        }
        References::initial(m.compiler_owned[slot / 64] & (1u64 << (slot % 64)) != 0)
    }
    /// Obtain the stable reference-count entry for a validated live slot.
    ///
    /// # Safety
    /// Hold this class lock with metadata access open. `s` must own this class
    /// and its type pool; `object` must come from a current lookup in this slab
    /// with no intervening slot transition. Use the returned pointer only while
    /// the same class lock remains held.
    unsafe fn reference_pointer(&mut self, s: &State, object: Object) -> Option<*mut u32> {
        // SAFETY: The class mutex protects this validated slab/slot and metadata access is open;
        // a pool-locked zero-filled bounded array is published only to this slab.
        let m = unsafe { &mut *self.meta(object.slab) };
        if m.reference_slots == 0 {
            // SAFETY: The class mutex protects this validated slab/slot and metadata access is
            // open; a pool-locked zero-filled bounded array is published only to this
            // slab.
            m.reference_slots = unsafe { s.types.lock().allocate_slots(self.slots)? };
        }
        Some(types::slot_pointer(
            m.reference_slots,
            self.slots,
            object.slot,
        ))
    }
    /// # Safety
    /// Hold this class lock with metadata open and exclusive authority to
    /// update the validated slot's stable, pool-bounded reference entry.
    unsafe fn write_references(&self, object: Object, value: References) {
        // SAFETY: The class mutex protects the validated Object and attached pool-checked slot
        // array; no array detaches while this slab remains occupied.
        let array = unsafe { (*self.meta(object.slab)).reference_slots };
        if array != 0 {
            // SAFETY: The class mutex protects the validated Object and attached pool-checked
            // slot array; no array detaches while this slab remains occupied.
            unsafe { types::slot_pointer(array, self.slots, object.slot).write(value.bits()) };
        } else if value.bits() != 0 {
            os::fatal("missing reference metadata");
        }
    }
    /// # Safety
    /// Hold the same class lock and metadata-access scope as `located`'s lookup,
    /// with no intervening ownership/reference change. This ends its owner-use
    /// validation; it must not subsequently be passed to `free`.
    pub unsafe fn begin_resize(&mut self, located: &Located) {
        let object = located.object;
        // SAFETY: locate validated this live slot under this same class lock.
        let m = unsafe { &mut *self.meta(object.slab) };
        let bit = 1u64 << (object.slot % 64);
        if m.resizing[object.slot / 64] & bit != 0 {
            os::fatal("allocation is being resized");
        }
        m.resizing[object.slot / 64] |= bit;
    }
    /// Update the requested extent of a same-class allocation.
    ///
    /// # Safety
    /// Hold the same class lock and metadata scope as the lookup of `located`,
    /// with exclusive owner authority and no intervening state change.
    /// `requested` must fit this slot and the compiled padding representation.
    pub unsafe fn resize_in_place(&mut self, located: &Located, requested: usize) {
        // SAFETY: the lookup and this update share the uninterrupted owning
        // lock, and its reference state determines whether the old tail is held.
        unsafe { self.resize_padding(located.object, requested, located.references.has_extra()) };
    }
    /// # Safety
    /// Hold this class lock with metadata open over the validated live object.
    /// The caller exclusively owns its padding. `retain` must preserve the
    /// old extent whenever any reference or admitted mover can still use it.
    unsafe fn resize_padding(&mut self, object: Object, requested: usize, retain: bool) {
        let logical = u16::try_from(
            object
                .usable
                .checked_sub(requested)
                .unwrap_or_else(|| os::fatal("invalid resized allocation extent")),
        )
        .unwrap_or_else(|_| os::fatal("resized padding too wide"));
        let retained = if retain {
            object.retained.max(requested)
        } else {
            requested
        };
        // SAFETY: the owning mutex stabilizes this initialized accessible slot.
        // Only newly relinquished bytes are cleared, beyond every retained
        // payload and before the canary. Its metadata pair is disjoint.
        unsafe {
            if retained < object.retained {
                core::ptr::write_bytes(
                    os::ptr(object.base + retained),
                    0,
                    object.retained - retained,
                );
            }
            self.padding(object.slab, object.slot).write(Padding {
                logical,
                retained: u16::try_from(object.usable - retained)
                    .unwrap_or_else(|_| os::fatal("retained padding too wide")),
            });
        }
        if retained != object.retained {
            crate::interop::update_extent(object.base, retained, false);
        }
    }
    /// Complete a previously admitted moving resize.
    ///
    /// # Safety
    /// Hold this class lock with metadata access open and the same resize
    /// admission that called [`Self::begin_resize`]. `address` must remain the
    /// exact registered busy base. If `retire` is true, the mover relinquishes
    /// its old owner after clearing the busy bit.
    pub unsafe fn finish_resize(&mut self, address: usize, retire: bool) {
        // SAFETY: admission pins this registered slot until this completion;
        // the class lock serializes reference changes and owner operations.
        let Located { object, references } = unsafe { self.locate_inner(address, false, true) };
        // SAFETY: lookup checked slab/slot bounds and committed extent.
        let m = unsafe { &mut *self.meta(object.slab) };
        let bit = 1u64 << (object.slot % 64);
        if m.resizing[object.slot / 64] & bit == 0 {
            os::fatal("invalid resize state");
        }
        m.resizing[object.slot / 64] &= !bit;
        if !references.has_extra() && object.retained > object.requested {
            // SAFETY: admission and this lock retain the now-idle owner; no
            // extra reference can use its former retained tail.
            unsafe { self.resize_padding(object, object.requested, false) };
        }
        if retire {
            // SAFETY: the busy bit is cleared under this lock; no owner transfer
            // raced it. Retirement retains any extra references before reclaim.
            unsafe { self.free_inner(object, references, None, None, false) };
        }
    }
    /// # Safety
    /// Hold this initialized class's mutex with metadata access open; `s` must
    /// own the class and its permanent type pool. Retain the containing
    /// allocation through an owner or counted reference until this operation
    /// authorizes release. A decrement releases a reference the caller owns;
    /// `expected` must represent its validated entry/type policy. Usable
    /// interiors are checked here, but a stale address cannot acquire a lifetime.
    pub unsafe fn reference(
        &mut self,
        s: &State,
        address: usize,
        expected: types::Expected,
        increment: bool,
    ) {
        // SAFETY: the class mutex stabilizes this reservation. locate_inner
        // validates the live slot, usable interior and canary before returning.
        let Located {
            object,
            references: mut value,
        } = unsafe { self.locate_inner(address, true, true) };
        if address != object.base && address - object.base >= object.retained {
            os::fatal("invalid reference interior");
        }
        // SAFETY: the validated slot retains its permanent type handle under
        // this lock; check_reference also validates the record's pool extent.
        unsafe {
            types::check_reference(
                expected,
                object.type_handle,
                increment,
                address != object.base,
            );
        };
        // Lookup already validated and read the reference state under this
        // same lock; type checking above does not change that slot's state.
        // Activate on either API operation. The snapshot above supplies this
        // allocation's stored model even if the process policy changed later.
        // SAFETY: the lock owns this live slot. Any new array is fully
        // initialized under the pool lock before attachment to the slab.
        let pointer = unsafe { self.reference_pointer(s, object) }
            .unwrap_or_else(|| os::fatal("reference metadata exhausted"));
        if increment {
            value.increment();
            // SAFETY: reference_pointer returned this exclusively locked,
            // aligned entry after checking its pool extent and slot index.
            unsafe { pointer.write(value.bits()) };
        } else {
            let reclaim = value.decrement();
            if reclaim {
                // SAFETY: lookup stabilized this slab and all neighbor states
                // under the same class lock, before final reference release.
                unsafe { self.check_adjacent(object) };
            }
            // SAFETY: the validated live slot and its attached array remain
            // exclusively locked; owner-resize state is stored separately.
            unsafe { self.write_references(object, value) };
            if reclaim {
                // SAFETY: the last manual retired reference or compiler owner
                // has been released. The lock now holds final slot ownership.
                // Decrement does not change the cleared flag, and this same
                // lock keeps the retirement state stable through reclamation.
                unsafe { self.reclaim(object, value.cleared(), false) };
            } else if !value.has_extra()
                && !value.retired()
                && !value.compiler_managed()
                && object.retained > object.requested
            {
                // SAFETY: the owner is live and no reference or mover retains
                // the old tail after this decrement under the same class lock.
                // A busy owner still pins its source for an admitted mover.
                unsafe {
                    if (*self.meta(object.slab)).resizing[object.slot / 64]
                        & (1u64 << (object.slot % 64))
                        == 0
                    {
                        self.resize_padding(object, object.requested, false);
                    }
                }
            }
        }
    }
    /// # Safety
    /// Hold this class lock with metadata open. `head` and `length` must match
    /// the same live partial list, maintained under this lock.
    unsafe fn choose_partial(&mut self, head: usize, length: usize) -> usize {
        if head == 0 || length == 0 || length > self.created {
            os::fatal("invalid partial slab count");
        }
        let selected = self.rng.uniform(length.min(c::SLAB_SELECTION_WINDOW));
        let mut at = head;
        for _ in 0..selected {
            // SAFETY: the class mutex stabilizes this list. Every traversed
            // nonzero link passes meta() bounds; selection is window-bounded.
            at = unsafe { (*self.meta(at - 1)).next };
            if at == 0 {
                os::fatal("missing partial slab");
            }
        }
        at - 1
    }
    #[allow(
        clippy::absurd_extreme_comparisons,
        reason = "A zero configured delay intentionally makes every unused slab eligible."
    )]
    /// # Safety
    /// Hold this class lock with metadata open. `head` must name this class's
    /// unused list, whose nodes remain stable throughout selection.
    unsafe fn choose_unused(&mut self, head: usize) -> Option<(usize, usize)> {
        let mut candidates = [(0usize, 0usize); c::SLAB_SELECTION_WINDOW];
        let mut at = head;
        let mut previous = 0;
        let mut visited = 0;
        let mut count = 0;
        // Each newly unused slab consumes a class epoch. Allow room for the
        // recent, ineligible prefix as well as the eligible selection window;
        // otherwise young cached slabs can hide every reusable older slab.
        let scan_limit = c::FREE_SLABS_MIN_REUSE_DELAY + c::SLAB_SELECTION_WINDOW;
        while at != 0 && visited < scan_limit && count < c::SLAB_SELECTION_WINDOW {
            // SAFETY: The class mutex stabilizes the unused list; meta() validates every nonzero
            // link before reading its epoch/next fields. Config bounds cap traversal
            // at delay + window, and at most window candidates enter the array.
            let m = unsafe { &*self.meta(at - 1) };
            if self.epoch.wrapping_sub(m.reusable_epoch) >= c::FREE_SLABS_MIN_REUSE_DELAY {
                candidates[count] = (at, previous);
                count += 1;
            }
            previous = at;
            at = m.next;
            visited += 1;
        }
        if count == 0 {
            return None;
        }
        Some(candidates[self.rng.uniform(count)])
    }
    /// Detach one eligible cached empty slab from a permanent bin.
    ///
    /// # Safety
    /// Hold this class lock with metadata access open. `bin` must be zero or a
    /// permanent bin owned by this class; its empty list and `self.empty_bytes`
    /// must be mutually consistent and contain only committed empty slabs.
    unsafe fn take_empty(&mut self, bin: usize) -> Option<usize> {
        let head = self.lists(bin).empty;
        // SAFETY: The class mutex protects the bounds-checked empty-list selection;
        // chosen/previous are distinct validated nodes and only copied links survive
        // mutation.
        let (chosen, previous) = unsafe { self.choose_unused(head) }?;
        // SAFETY: The class mutex protects the bounds-checked empty-list selection;
        // chosen/previous are distinct validated nodes and only copied links survive
        // mutation.
        let next = unsafe { (*self.meta(chosen - 1)).next };
        if previous == 0 {
            self.lists(bin).empty = next;
        } else {
            // SAFETY: The class mutex protects the bounds-checked empty-list selection;
            // chosen/previous are distinct validated nodes and only copied links survive
            // mutation.
            unsafe { (*self.meta(previous - 1)).next = next };
        }
        self.empty_bytes -= self.slab_size;
        Some(chosen - 1)
    }
    /// # Safety
    /// Hold this class lock with metadata open. `index` must identify a
    /// committed nonfull slab outside its permanent bin's partial list.
    unsafe fn prepend_partial(&mut self, index: usize) {
        // SAFETY: meta bounds the slab; its permanent bin is class-owned.
        let bin = unsafe { (*self.meta(index)).bin };
        let (head, count) = {
            let lists = self.lists(bin);
            (lists.partial, lists.partial_count)
        };
        if (head == 0) != (count == 0) || count >= self.created {
            os::fatal("invalid partial slab count");
        }
        let count = count
            .checked_add(1)
            .unwrap_or_else(|| os::fatal("partial slab count overflow"));
        if head == index + 1 {
            os::fatal("cyclic partial slab link")
        }
        // SAFETY: The class mutex protects this committed slab and its validated neighbor. The
        // head cannot equal the new node; the local node borrow ends before another node
        // is accessed.
        let m = unsafe { &mut *self.meta(index) };
        m.prev = 0;
        m.next = head;
        if head != 0 {
            // SAFETY: The class mutex protects this committed slab and its validated neighbor.
            // The head cannot equal the new node; the local node borrow ends before
            // another node is accessed.
            unsafe {
                (*self.meta(head - 1)).prev = index + 1;
            }
        }
        let lists = self.lists(bin);
        lists.partial = index + 1;
        lists.partial_count = count;
    }
    /// # Safety
    /// Hold this class lock with metadata open. `index` must identify a
    /// committed member of its permanent bin's partial list.
    unsafe fn remove_partial(&mut self, index: usize) {
        // Copy links before changing neighboring records: no mutable reference
        // aliases another node, even if a damaged link points back to this node.
        let node = self.meta(index);
        // SAFETY: meta bounds this class-owned slab and its permanent bin.
        let bin = unsafe { (*node).bin };
        let (head, count) = {
            let lists = self.lists(bin);
            (lists.partial, lists.partial_count)
        };
        if head == 0 || count == 0 || count > self.created {
            os::fatal("invalid partial slab count");
        }
        // SAFETY: The class mutex stabilizes these committed nodes; links are copied before
        // mutation, self-links and neighbor back-links are checked, and raw node accesses
        // do not retain aliased mutable references.
        let (prev, next) = unsafe { ((*node).prev, (*node).next) };
        if (prev == 0 && next == 0) != (count == 1) {
            os::fatal("invalid partial slab count");
        }
        if prev == index + 1 || next == index + 1 {
            os::fatal("cyclic partial slab link")
        }
        if prev == 0 {
            if self.lists(bin).partial != index + 1 {
                os::fatal("invalid partial slab head")
            }
            self.lists(bin).partial = next;
        } else {
            // SAFETY: The class mutex stabilizes these committed nodes; links are copied before
            // mutation, self-links and neighbor back-links are checked, and raw node
            // accesses do not retain aliased mutable references.
            unsafe {
                let previous = self.meta(prev - 1);
                if (*previous).next != index + 1 {
                    os::fatal("invalid partial slab link")
                }
                (*previous).next = next;
            }
        }
        if next != 0 {
            // SAFETY: The class mutex stabilizes these committed nodes; links are copied before
            // mutation, self-links and neighbor back-links are checked, and raw node
            // accesses do not retain aliased mutable references.
            unsafe {
                let following = self.meta(next - 1);
                if (*following).prev != index + 1 {
                    os::fatal("invalid partial slab link")
                }
                (*following).prev = prev;
            }
        }
        // SAFETY: The class mutex stabilizes these committed nodes; links are copied before
        // mutation, self-links and neighbor back-links are checked, and raw node accesses
        // do not retain aliased mutable references.
        unsafe {
            (*node).next = 0;
            (*node).prev = 0;
        }
        self.lists(bin).partial_count = count - 1;
    }
    /// Place one protected empty slab into delayed free-list reuse.
    ///
    /// # Safety
    /// Hold this class lock with metadata access open. `index` must identify a
    /// committed empty slab that has been detached from every partial/empty
    /// list, has inaccessible purged backing, and retains its permanent bin.
    unsafe fn enqueue_free(&mut self, index: usize) {
        let mut entry = index + 1;
        if self.free_random_length != 0 {
            let at = self.rng.uniform(self.free_random_length);
            core::mem::swap(&mut entry, &mut self.free_random[at]);
            if entry == 0 {
                return;
            }
        }
        // A shared random-quarantine entry may belong to another type. Route
        // the released slab, not the incoming slab, to its permanent list.
        // SAFETY: meta bounds the released slab under the owning class lock.
        let bin = unsafe { (*self.meta(entry - 1)).bin };
        // SAFETY: The class mutex owns this emptied slab and quarantine FIFO; meta() validates
        // each encoded node, and detached slabs cannot contain live payload references.
        unsafe {
            (*self.meta(entry - 1)).next = 0;
        }
        let tail = self.lists(bin).free_tail;
        if tail == 0 {
            self.lists(bin).free_head = entry;
        } else {
            // SAFETY: The class mutex owns this emptied slab and quarantine FIFO; meta()
            // validates each encoded node, and detached slabs cannot contain live payload
            // references.
            unsafe {
                (*self.meta(tail - 1)).next = entry;
            }
        }
        self.lists(bin).free_tail = entry;
    }
    fn note_pressure(&self) {
        // A trailing fragment smaller than one slab cannot hold a slot or a guard.
        let capacity_bytes = self.max_slabs * self.slab_size;
        let consumed_bytes = self.created * self.slab_size;
        crate::runtime::note_slab_pressure(consumed_bytes, capacity_bytes);
    }
    /// # Safety
    /// Hold this initialized class's lock with metadata open. `bin` and
    /// `type_handle` must identify its matching permanent placement bin and
    /// record, or both be zero for generic storage.
    unsafe fn create(&mut self, type_handle: usize, bin: usize) -> Option<usize> {
        let index = self.created;
        if index >= self.max_slabs {
            os::set_errno(os::ENOMEM);
            os::allocation_failure(2);
            return None;
        }
        let bytes = os::page((index + 1).checked_mul(metadata_size(self.class))?)?;
        if bytes > self.committed {
            if !os::metadata_rw(self.metadata + self.committed, bytes - self.committed) {
                return None;
            }
            self.committed = bytes;
        }
        if self.class != 0 && !os::protect(self.address(index), self.slab_size, os::RW) {
            // Failed mprotect can have enabled only part of this unused slab.
            os::protect_required(self.address(index), self.slab_size, 0);
            return None;
        }
        self.created += 1;
        self.unguarded -= 1;
        if self.unguarded == 0 {
            if self.created < self.max_slabs {
                os::install_guard(self.address(self.created), self.slab_size);
                self.created += 1;
            }
            self.unguarded = self.rng.uniform(c::GUARD_SLABS_INTERVAL) + 1;
        }
        // Guard slabs consume class capacity too, including the final slab in
        // a small isolated region. Observe the high-water mark after insertion.
        self.note_pressure();
        let canary_nonce = self.rng.u64();
        // SAFETY: The class mutex exclusively initializes a newly committed zero-valid Slab.
        // meta() checks its index; user access is established before publication and the
        // node borrow ends before list updates.
        unsafe {
            let m = &mut *self.meta(index);
            m.kind = 1;
            m.canary_nonce = canary_nonce;
            m.type_handle = type_handle;
            m.bin = bin;
            self.prepend_partial(index);
        }
        if c::STATS && self.class != 0 {
            self.slab_allocated += self.slab_size;
        }
        Some(index)
    }
    /// # Safety
    /// Hold this initialized class's lock with metadata open. `s` must own this
    /// class, and any nonzero `type_handle` must identify a permanent type
    /// record in `s`. `requested` must fit the selected usable slot, with a
    /// padding length representable as u16. Allocation routing checks this
    /// geometry; the independent geometry fixture checks every small request.
    pub unsafe fn allocate(
        &mut self,
        s: &State,
        type_handle: usize,
        requested: usize,
    ) -> Option<usize> {
        let bin = if type_handle == 0 {
            0
        } else {
            // Initialization records the common arena or the extra row for a
            // private domain. The bin still validates its bounds and class owner.
            let arena = self.bin_row;
            // SAFETY: intern supplied a permanent handle; metadata is open.
            // This type/arena/class bin has exactly one protecting class lock.
            let (bin, created) = unsafe {
                types::slab_bin(s, type_handle, arena, self.class, self.start, self.bins)
            }?;
            if created {
                self.bins = bin;
            }
            bin
        };
        self.epoch = self.epoch.wrapping_add(1);
        if self.lists(bin).partial == 0 {
            // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass meta()
            // bounds. Writable slab geometry bounds the exclusively selected unused slot,
            // pool arrays validate their extents and no metadata borrow survives list
            // mutation.
            if let Some(index) = unsafe { self.take_empty(bin) } {
                // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass
                // meta() bounds. Writable slab geometry bounds the exclusively selected
                // unused slot, pool arrays validate their extents and no metadata borrow
                // survives list mutation.
                unsafe {
                    (*self.meta(index)).kind = 1;
                    self.prepend_partial(index);
                }
            // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass meta()
            // bounds. Writable slab geometry bounds the exclusively selected unused slot,
            // pool arrays validate their extents and no metadata borrow survives list
            // mutation.
            } else if let Some((entry, previous)) = {
                let head = self.lists(bin).free_head;
                // SAFETY: the class lock protects the per-type head;
                // choose_unused bounds each protected-empty list entry.
                unsafe { self.choose_unused(head) }
            } {
                let index = entry - 1;
                if self.class != 0 && !os::protect(self.address(index), self.slab_size, os::RW) {
                    // Keep protected empty storage inaccessible on failed reuse.
                    os::protect_required(self.address(index), self.slab_size, 0);
                    return None;
                }
                // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass
                // meta() bounds. Writable slab geometry bounds the exclusively selected
                // unused slot, pool arrays validate their extents and no metadata borrow
                // survives list mutation.
                let next = unsafe { (*self.meta(index)).next };
                if previous == 0 {
                    self.lists(bin).free_head = next;
                } else {
                    // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass
                    // meta() bounds. Writable slab geometry bounds the exclusively
                    // selected unused slot, pool arrays validate their extents and no
                    // metadata borrow survives list mutation.
                    unsafe { (*self.meta(previous - 1)).next = next };
                }
                if self.lists(bin).free_tail == entry {
                    self.lists(bin).free_tail = previous;
                }
                let canary_nonce = self.rng.u64();
                // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass
                // meta() bounds. Writable slab geometry bounds the exclusively selected
                // unused slot, pool arrays validate their extents and no metadata borrow
                // survives list mutation.
                unsafe {
                    let m = &mut *self.meta(index);
                    m.kind = 1;
                    m.canary_nonce = canary_nonce;
                    self.prepend_partial(index);
                }
                if c::STATS && self.class != 0 {
                    self.slab_allocated += self.slab_size;
                }
            } else {
                // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass
                // meta() bounds. Writable slab geometry bounds the exclusively selected
                // unused slot, pool arrays validate their extents and no metadata borrow
                // survives list mutation.
                unsafe {
                    self.create(type_handle, bin)?;
                }
            }
        }
        let (head, count) = {
            let lists = self.lists(bin);
            (lists.partial, lists.partial_count)
        };
        // SAFETY: this class lock protects the same per-type list, count and
        // traversal; only locked prepend/remove operations change them.
        let index = unsafe { self.choose_partial(head, count) };
        // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass meta()
        // bounds. Writable slab geometry bounds the exclusively selected unused slot,
        // pool arrays validate their extents and no metadata borrow survives list
        // mutation.
        let m = unsafe { &mut *self.meta(index) };
        if m.type_handle != type_handle || m.bin != bin {
            os::fatal("slab type isolation mismatch");
        }
        // SAFETY: the selected type-owned slab is live under this class lock.
        let TakenSlot { base, slot, zeroed } = unsafe { self.take_slot(s, index) };
        let usable = self.capacity();
        let length = u16::try_from(
            usable
                .checked_sub(requested)
                .unwrap_or_else(|| os::fatal("invalid allocation request extent")),
        )
        .unwrap_or_else(|_| os::fatal("allocation padding too wide"));
        // SAFETY: take_slot exclusively initialized this exact live slot under
        // the same class lock. Its full metadata pair and payload are committed;
        // requested..usable is allocator-owned padding, disjoint from the canary.
        unsafe {
            self.padding(index, slot).write(Padding {
                logical: length,
                retained: length,
            });
            if length != 0 && !zeroed {
                core::ptr::write_bytes(os::ptr(base + requested), 0, usize::from(length));
            }
        }
        Some(base)
    }
    /// # Safety
    /// Hold this class lock with metadata access open. `index` must identify a
    /// committed nonfull partial slab with a validated permanent type owner, and
    /// `s` must be the initialized allocator state containing its type pool.
    unsafe fn take_slot(&mut self, s: &State, index: usize) -> TakenSlot {
        let privileged = crate::runtime::privileged();
        // SAFETY: allocation selected a live, committed slab under this lock.
        let m = unsafe { &mut *self.meta(index) };
        // SAFETY: the locked slab retains its original permanent type record.
        let assurances = unsafe { types::allocation_assurances(m.type_handle) };
        let compiler_managed = assurances.compiler_managed();
        if m.count >= self.slots {
            os::fatal("full slab in partial list");
        }
        let slot = if c::SLOT_RANDOMIZE {
            let first = self.rng.uniform(self.slots);
            if m.used[first / 64] & (1u64 << (first % 64)) == 0 {
                first
            } else {
                // Direct hits and the independent uniform-free fallback give
                // every free slot probability 1/N + (N-F)/(N*F) = 1/F.
                let rank = self.rng.uniform(self.slots - m.count);
                crate::slot_bitmap::free_by_rank(&m.used, self.slots, rank)
                    .unwrap_or_else(|| os::fatal("invalid free-slot population"))
            }
        } else {
            crate::slot_bitmap::first_free(&m.used, self.slots, 0)
                .unwrap_or_else(|| os::fatal("full slab in partial list"))
        };
        let base = self.address(index) + slot * self.size;
        let mut zeroed = false;
        if self.class != 0 {
            // SAFETY: slot selection and metadata reservation leave this unused
            // slot exclusively owned with accessible backing under the class lock.
            unsafe { self.check_inactive(m, index, slot, base) };
            if c::WRITE_AFTER_FREE_CHECK
                && assurances.write_after_free_check_required(&mut self.rng)
            {
                // locate/slot selection proved this live mapping's bounded
                // slot extent. It is exclusively owned under the class lock.
                let bytes =
                    // SAFETY: The class lock exclusively owns the unused slot; committed writable
                    // slab geometry bounds size minus canary, and no user allocation can
                    // alias this zero-check slice yet.
                    unsafe { core::slice::from_raw_parts(os::ptr(base), self.size - c::CANARY) };
                if !crate::memory::all_zero(bytes) {
                    os::fatal("detected write after free");
                }
                zeroed = true;
            }
            if c::TRACK_SLAB_DIRTY && m.dirty[slot / 64] & (1u64 << (slot % 64)) != 0 {
                // SAFETY: the class lock exclusively owns this unreturned slot;
                // its checked usable extent excludes the trailing canary.
                unsafe { core::ptr::write_bytes(os::ptr(base), 0, self.size - c::CANARY) };
                zeroed = true;
            }
            if c::CANARY != 0 {
                let nonce = self.rng.u64();
                // SAFETY: the class mutex exclusively owns this unused slot.
                // Its old inactive tag and payload have already been checked.
                // The bounded aligned nonce is disjoint from the slab header
                // and padding pairs; only raw metadata access is available.
                unsafe { self.nonce(index, slot).write(nonce) };
                let active = if self.cache_allowed {
                    self.canary_cache.prepare(
                        &s.canaries,
                        index,
                        self.cache_key(m, index),
                        slot,
                        base,
                        nonce,
                    )
                } else {
                    None
                }
                .unwrap_or_else(|| s.canaries.value(base, m.type_handle, nonce, true));
                // SAFETY: The class mutex owns slab lists and slot bitmaps; chosen nodes pass
                // meta() bounds. Writable slab geometry bounds the exclusively selected
                // unused slot, pool arrays validate their extents and no metadata borrow
                // survives list mutation.
                unsafe {
                    os::pointer::<u64>(base + self.size - c::CANARY).write_unaligned(active);
                }
            }
        }
        m.used[slot / 64] |= 1u64 << (slot % 64);
        if compiler_managed {
            m.compiler_owned[slot / 64] |= 1u64 << (slot % 64);
        } else {
            m.compiler_owned[slot / 64] &= !(1u64 << (slot % 64));
        }
        if c::TRACK_SLAB_DIRTY {
            m.dirty[slot / 64] &= !(1u64 << (slot % 64));
        }
        m.count += 1;
        if privileged {
            m.privileged[slot / 64] |= 1u64 << (slot % 64);
            if !m.privileged_seen {
                m.privileged_seen = true;
                crate::runtime::allocated(self.slab_size);
                // This slab may predate privileged mode. Its first privileged
                // allocation must also observe capacity consumed before activation.
                self.note_pressure();
            }
        }
        if m.count == self.slots {
            // SAFETY: this full slab is linked exactly once under the class lock;
            // no metadata borrow is used after its list mutation.
            unsafe { self.remove_partial(index) };
        }
        if c::STATS {
            self.allocated += if self.class == 0 { 0 } else { self.size };
            self.nmalloc = self.nmalloc.wrapping_add(1);
        }
        TakenSlot { base, slot, zeroed }
    }
    /// # Safety
    /// Hold this initialized class's lock with metadata open. The returned
    /// snapshot may only authorize owner operations under this same lock before
    /// any intervening ownership/reference or slot-resize-state change.
    pub unsafe fn locate(&mut self, address: usize, interior: bool) -> Located {
        // SAFETY: The class mutex and metadata-access scope keep class metadata stable;
        // locate_inner checks reservation membership, committed/live slab and slot
        // lifetime before any payload read.
        unsafe { self.locate_inner(address, interior, false) }
    }
    /// # Safety
    /// Hold this class lock with metadata open and retain the allocation by
    /// ownership or a counted reference. Query sampling mutates only this
    /// exclusively locked class's RNG; no snapshot may outlive the lock.
    pub unsafe fn locate_query(&mut self, address: usize, interior: bool) -> Object {
        // SAFETY: The class mutex keeps metadata stable; locate_inner retains
        // range/lifetime/canary checks while permitting a registered retired/busy
        // allocation held by a reference or its mover.
        let object = unsafe { self.locate_inner(address, interior, true) }.object;
        if interior && address - object.base > object.requested {
            os::fatal("invalid malloc_object_size (padding)");
        }
        object
    }
    /// # Safety
    /// Hold this initialized class lock with metadata open. A managed input
    /// must be held by its owner or a counted reference; address membership
    /// alone cannot establish lifetime. Keep the result in this lock scope.
    pub unsafe fn reference_candidate(&mut self, address: usize) -> Option<Object> {
        if address < self.start || address >= self.start + self.region_size {
            return None;
        }
        let index = self.slab_divisor.divide(address - self.start);
        if index >= self.created || (index + 1) * metadata_size(self.class) > self.committed {
            return None;
        }
        // SAFETY: the class lock stabilizes this committed metadata; candidate
        // checks do not read payload and return None for released/reserved storage.
        let m = unsafe { &*self.meta(index) };
        let offset = address - self.address(index);
        let slot = self.size_divisor.divide(u32::try_from(offset).ok()?);
        if m.kind != 1
            || slot >= self.slots
            || m.used[slot / 64] & (1u64 << (slot % 64)) == 0
            || m.quarantined[slot / 64] & (1u64 << (slot % 64)) != 0
        {
            return None;
        }
        let base = self.address(index) + slot * self.size;
        let usable = self.capacity();
        // SAFETY: the live slot and entire metadata stride were checked above;
        // its padding pair was initialized before allocation publication.
        let padding = unsafe { self.padding(index, slot).read() };
        let retained = usable
            .checked_sub(usize::from(padding.retained))
            .unwrap_or_else(|| os::fatal("invalid retained padding"));
        // Queries accept one-past and report zero remaining bytes. Allowances
        // must name storage inside the usable extent, or a zero-size base only.
        if address != base && address - base >= retained {
            return None;
        }
        // SAFETY: live bitmap and full metadata extent were established above;
        // locate_inner additionally validates usable bounds and accessible canaries.
        Some(unsafe { self.locate_inner(address, true, true) }.object)
    }
    /// # Safety
    /// Hold this initialized class's lock with metadata open. The operation's
    /// address is checked before any slot payload or attached-reference access;
    /// no returned snapshot may outlive this stable locked operation.
    unsafe fn locate_inner(&mut self, address: usize, interior: bool, reference: bool) -> Located {
        if address < self.start || address >= self.start + self.region_size {
            os::fatal("invalid slab address");
        }
        let index = self.slab_divisor.divide(address - self.start);
        if index >= self.created {
            os::fatal("unallocated slab address");
        }
        // SAFETY: Reservation/created/live/slot checks bound this committed metadata and
        // currently writable payload. The class mutex prevents reclaim during the
        // canary/type-owner reads; attached reference arrays pass pool bounds.
        let m = unsafe { &*self.meta(index) };
        if m.kind != 1 {
            os::fatal("non-live slab address");
        }
        let offset = address - self.address(index);
        let slot = self
            .size_divisor
            .divide(u32::try_from(offset).unwrap_or_else(|_| os::fatal("invalid slab offset")));
        if slot >= self.slots {
            os::fatal("invalid slab padding address");
        }
        let base = self.address(index) + slot * self.size;
        if !interior && base != address {
            os::fatal("invalid unaligned allocation pointer");
        }
        if m.used[slot / 64] & (1u64 << (slot % 64)) == 0 {
            os::fatal("invalid or double free");
        }
        if m.quarantined[slot / 64] & (1u64 << (slot % 64)) != 0 {
            os::fatal("invalid allocation pointer (quarantine)");
        }
        let usable = self.capacity();
        // SAFETY: this live slot's metadata stride includes its initialized
        // padding pair, stabilized by the uninterrupted class lock.
        let padding = unsafe { self.padding(index, slot).read() };
        if padding.retained > padding.logical {
            os::fatal("invalid allocation padding metadata");
        }
        let requested = usable
            .checked_sub(usize::from(padding.logical))
            .unwrap_or_else(|| os::fatal("invalid allocation request metadata"));
        let retained = usable
            .checked_sub(usize::from(padding.retained))
            .unwrap_or_else(|| os::fatal("invalid retained padding metadata"));
        if interior && address - base > retained {
            os::fatal("invalid malloc_object_size (canary)");
        }
        let type_handle = m.type_handle;
        let object = Object {
            class: self.class,
            slab: index,
            slot,
            base,
            usable,
            requested,
            retained,
            type_handle,
        };
        // SAFETY: this slot and its optional reference array were range-checked
        // under the class lock. Cleared retirement may have inaccessible payload.
        let references = unsafe { self.references(m, slot) };
        if !reference {
            if m.resizing[slot / 64] & (1u64 << (slot % 64)) != 0 {
                os::fatal("allocation is being resized");
            }
            references.check_owned();
        }
        if !references.cleared() {
            // SAFETY: owner/reference lookup retains accessible initialized
            // backing. The recorded retained extent excludes every legal
            // payload alias from the allocator-owned padding slice.
            unsafe { crate::padding::check(base, retained, usable, type_handle) };
        }
        if (reference || !interior)
            && self.class != 0
            && c::CANARY != 0
            && !references.cleared()
            // SAFETY: the live slot's validated slab retains its original
            // immutable record. Type, geometry and ownership checks above
            // remain mandatory, independently of the caller's access claims.
            && unsafe { types::active_canary_required(type_handle, &mut self.rng) }
        {
            // SAFETY: owner-state validation precedes payload access. This live
            // or retained, uncleared allocation has an accessible checked canary.
            let actual = unsafe { os::pointer::<u64>(base + usable).read_unaligned() };
            // SAFETY: this locked live slot retains its initialized allocation
            // nonce and any refreshed cached state until final reclamation.
            let expected = unsafe { self.slot_canary(m, index, slot, base, true) };
            if actual != expected {
                os::fatal("canary corrupted");
            }
        }
        Located { object, references }
    }
    /// # Safety
    /// `located` must be an owned lookup from this class in the same uninterrupted
    /// lock/access scope, with no intervening ownership/reference change or
    /// slot-resize-state change. No payload use may follow retirement/reclamation.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "Retirement consumes the non-Copy lookup so the same snapshot cannot authorize a second free."
    )]
    pub unsafe fn free(
        &mut self,
        located: Located,
        expected_type: Option<types::Expected>,
        expected_size: Option<usize>,
    ) {
        // SAFETY: the caller holds the class lock and supplies a validated owned
        // object. Only this explicit-free entry may use unsafe allowances.
        unsafe {
            self.free_inner(
                located.object,
                located.references,
                expected_type,
                expected_size,
                true,
            );
        };
    }
    /// # Safety
    /// Hold this class lock with metadata open. `object` and `references` must
    /// come from the same current validated lookup; only the caller's cleared
    /// resize bit may have changed. Expected type/size checks precede retirement.
    unsafe fn free_inner(
        &mut self,
        object: Object,
        mut references: References,
        expected_type: Option<types::Expected>,
        expected_size: Option<usize>,
        explicit: bool,
    ) {
        if expected_size.is_some_and(|size| size != g::SIZES[self.class]) {
            os::fatal("sized deallocation mismatch (small)");
        }
        if explicit || expected_type.is_some() {
            let expected = expected_type.unwrap_or(types::Expected::GENERIC);
            // SAFETY: The class mutex owns a locate-validated Object and immutable type handle;
            // type/size checks precede retirement, and a nonzero extra count returns
            // before any reclaim.
            unsafe {
                types::check(expected, object.type_handle);
            }
        }
        // SAFETY: object and all adjacent slot states remain stabilized by
        // this lookup's uninterrupted class lock, before any retirement.
        unsafe { self.check_adjacent(object) };
        // The lookup's reference state remains current under this same class
        // lock; expected type/size validation does not mutate the slot.
        // SAFETY: the current locked object retains its immutable original record.
        if !(unsafe { types::uncounted(object.type_handle) }
            || (explicit && crate::interop::force_free(object.base)))
            && references.retire()
        {
            if crate::runtime::zero_retired() && !references.compiler_managed() {
                // SAFETY: the owner has retired under this lock; zero only its
                // usable payload, then protect only pages exclusive to this slot.
                unsafe {
                    if self.class != 0 {
                        core::ptr::write_bytes(os::ptr(object.base), 0, object.usable);
                        if self.independent_pages(object) {
                            os::protect_required(object.base, self.size, 0);
                            os::purge(object.base, self.size);
                        }
                    }
                }
                references.mark_cleared();
            }
            // SAFETY: The class mutex owns a locate-validated Object and immutable type handle;
            // type/size checks precede retirement, and a nonzero extra count returns
            // before any reclaim.
            unsafe { self.write_references(object, references) };
            return;
        }
        // SAFETY: The class mutex owns a locate-validated Object and immutable type handle;
        // type/size checks precede retirement, and a nonzero extra count returns before
        // any reclaim. Retirement leaves the cleared flag unchanged; the same
        // class lock stabilizes that snapshot until reclamation consumes it.
        unsafe { self.reclaim(object, references.cleared(), explicit) };
    }
    /// # Safety
    /// Hold this class lock with metadata open and final reclamation authority
    /// over the validated `object`. Counts must permit reclamation (or an
    /// explicit free allowance must authorize it); no live payload use remains.
    /// `cleared` must match the retirement state read or updated by this same
    /// operation under the class lock. `permissions_checked` may be true only
    /// when this same operation already called `force_free` under the allocation
    /// lock; no new allowance for this allocation can register before unlock.
    unsafe fn reclaim(&mut self, object: Object, cleared: bool, permissions_checked: bool) {
        // Explicit free already revoked this generation's permissions under the
        // same lock. Final reference release and moving realloc still check here.
        if !permissions_checked {
            let _allowance = crate::interop::force_free(object.base);
        }
        self.epoch = self.epoch.wrapping_add(1);
        if cleared && self.class != 0 {
            if self.independent_pages(object) {
                os::protect_required(object.base, self.size, os::RW);
            } else {
                // SAFETY: shared-page retirement deliberately retained writable
                // backing. Final release owns the full checked usable extent.
                let bytes =
                    unsafe { core::slice::from_raw_parts(os::ptr(object.base), object.usable) };
                if !crate::memory::all_zero(bytes) {
                    os::fatal("detected write after free in retained allocation");
                }
            }
        }
        // SAFETY: The class mutex holds final ownership of this validated zero-reference slot.
        // Geometry bounds zeroing and slot metadata; quarantined addresses/slots/bits are
        // checked before release and no live payload borrow survives reuse.
        unsafe { self.write_references(object, References::ZERO) };
        if self.class != 0 && c::ZERO_ON_FREE {
            // SAFETY: The class mutex holds final ownership of this validated zero-reference
            // slot. Geometry bounds zeroing and slot metadata; quarantined
            // addresses/slots/bits are checked before release and no live payload borrow
            // survives reuse.
            unsafe {
                core::ptr::write_bytes(os::ptr(object.base), 0, self.size - c::CANARY);
            }
        }
        // SAFETY: The class mutex holds final ownership of this validated zero-reference slot.
        // Geometry bounds zeroing and slot metadata; quarantined addresses/slots/bits are
        // checked before release and no live payload borrow survives reuse.
        let m = unsafe { &mut *self.meta(object.slab) };
        if self.class != 0 && c::CANARY != 0 {
            // SAFETY: final reclamation owns this accessible checked slot. A
            // destructive page was reopened above; held payloads never get here.
            unsafe { self.install_inactive(m, object) };
        }
        if c::TRACK_SLAB_DIRTY {
            m.dirty[object.slot / 64] |= 1u64 << (object.slot % 64);
        }
        if c::STATS {
            self.allocated -= if self.class == 0 { 0 } else { self.size };
            self.ndalloc = self.ndalloc.wrapping_add(1);
        }
        if !c::HAS_SLAB_QUARANTINE
            || m.retiring
            || m.privileged[object.slot / 64] & (1u64 << (object.slot % 64)) != 0
        {
            // SAFETY: The class mutex holds final ownership of this validated zero-reference
            // slot. Geometry bounds zeroing and slot metadata; quarantined
            // addresses/slots/bits are checked before release and no live payload borrow
            // survives reuse.
            unsafe {
                self.release(object);
                if self.retiring_quarantine {
                    self.drain_retiring();
                }
            };
            return;
        }
        m.quarantined[object.slot / 64] |= 1u64 << (object.slot % 64);
        m.quarantine_purged = false;
        let mut target = object.base;
        let random_len = self.random_length;
        if random_len != 0 {
            let at = self.rng.uniform(random_len);
            core::mem::swap(&mut target, &mut self.random[at]);
            if target == 0 {
                return;
            }
        }
        let queue_len = self.queue_length;
        if queue_len != 0 {
            if self.queue_index >= queue_len {
                os::fatal("invalid slab quarantine queue index");
            }
            core::mem::swap(&mut target, &mut self.queue[self.queue_index]);
            self.queue_index += 1;
            if self.queue_index == queue_len {
                self.queue_index = 0;
            }
            if target == 0 {
                return;
            }
        }
        if target < self.start || target >= self.start + self.region_size {
            os::fatal("invalid quarantine address");
        }
        let index = self.slab_divisor.divide(target - self.start);
        let slot = self.size_divisor.divide(
            u32::try_from(target - self.address(index))
                .unwrap_or_else(|_| os::fatal("invalid quarantine offset")),
        );
        if slot >= self.slots || target != self.address(index) + slot * self.size {
            os::fatal("invalid quarantine slot");
        }
        // SAFETY: The class mutex holds final ownership of this validated zero-reference slot.
        // Geometry bounds zeroing and slot metadata; quarantined addresses/slots/bits are
        // checked before release and no live payload borrow survives reuse.
        unsafe {
            if (*self.meta(index)).quarantined[slot / 64] & (1u64 << (slot % 64)) == 0 {
                os::fatal("invalid quarantine state");
            }
            (*self.meta(index)).quarantined[slot / 64] &= !(1u64 << (slot % 64));
            self.release(Object {
                slab: index,
                slot,
                base: target,
                ..object
            });
        }
    }
    /// # Safety
    /// Hold this class lock with metadata open. `object` must be an actually
    /// reclaimed slot, detached from quarantine before release, with accessible
    /// backing until this method performs protection/purge. No holders remain.
    unsafe fn release(&mut self, object: Object) {
        if object.slot >= self.slots {
            os::fatal("invalid release slot")
        }
        // SAFETY: The class mutex owns this validated used slot after quarantine release.
        // Count/bitmap checks precede updates; arrays detach and recycle only once the
        // entire slab is empty, with no retained metadata borrow.
        let m = unsafe { &*self.meta(object.slab) };
        // SAFETY: final release owns this reclaimed/quarantined slot before any
        // page protection, purge or list publication can make its bytes unavailable.
        unsafe { self.check_inactive(m, object.slab, object.slot, object.base) };
        if m.count == 0
            || m.count > self.slots
            || m.used[object.slot / 64] & (1u64 << (object.slot % 64)) == 0
        {
            os::fatal("invalid release state");
        }
        let privileged = m.privileged[object.slot / 64] & (1u64 << (object.slot % 64)) != 0;
        let retiring = m.retiring || privileged;
        if retiring {
            let newly_retiring = !m.retiring;
            let waste = if newly_retiring {
                self.slab_size - (m.count - 1) * self.size
            } else {
                self.size
            };
            if newly_retiring && m.quarantined.iter().any(|&bits| bits != 0) {
                self.retiring_quarantine = true;
            }
            if !m.retiring && m.count < self.slots {
                // SAFETY: this not-full live slab is on its permanent type list;
                // retire it before releasing any privileged address for reuse.
                unsafe { self.remove_partial(object.slab) };
            }
            // SAFETY: the class lock exclusively owns the committed metadata;
            // the validated slot is live and no previous borrow survives mutation.
            let m = unsafe { &mut *self.meta(object.slab) };
            m.retiring = true;
            m.used[object.slot / 64] &= !(1u64 << (object.slot % 64));
            m.privileged[object.slot / 64] &= !(1u64 << (object.slot % 64));
            m.count -= 1;
            crate::runtime::retired(waste);
            if m.count != 0
                && self.class != 0
                && self.independent_pages(object)
                && os::protect(object.base, self.size, 0)
            {
                // An exclusive whole-slot page range can be discarded while
                // neighboring allocations remain live. ENOMEM defers this
                // optional trim until the entire retiring slab is empty.
                os::purge(object.base, self.size);
            }
            if m.count == 0 {
                if self.class != 0 {
                    os::protect_required(self.address(object.slab), self.slab_size, 0);
                    os::purge(self.address(object.slab), self.slab_size);
                    if c::STATS {
                        self.slab_allocated -= self.slab_size;
                    }
                }
                m.kind = 4;
                let array = m.reference_slots;
                m.reference_slots = 0;
                if array != 0 {
                    // SAFETY: this permanently retired slab is empty; all reference
                    // entries are zero and the detached array has no live users.
                    unsafe { types::recycle_slots(array, self.slots) };
                }
            }
            return;
        }
        // SAFETY: The class mutex owns this validated used slot after quarantine release.
        // Count/bitmap checks precede updates; arrays detach and recycle only once the
        // entire slab is empty, with no retained metadata borrow.
        if unsafe { (*self.meta(object.slab)).count } == self.slots {
            // SAFETY: The class mutex owns this validated used slot after quarantine release.
            // Count/bitmap checks precede updates; arrays detach and recycle only once
            // the entire slab is empty, with no retained metadata borrow.
            unsafe {
                self.prepend_partial(object.slab);
            }
        }
        // SAFETY: The class mutex owns this validated used slot after quarantine release.
        // Count/bitmap checks precede updates; arrays detach and recycle only once the
        // entire slab is empty, with no retained metadata borrow.
        let m = unsafe { &mut *self.meta(object.slab) };
        m.used[object.slot / 64] &= !(1u64 << (object.slot % 64));
        m.count -= 1;
        if m.count != 0 {
            return;
        }
        if m.reference_slots != 0 {
            let slots = m.reference_slots;
            m.reference_slots = 0;
            // SAFETY: The class mutex owns this validated used slot after quarantine release.
            // Count/bitmap checks precede updates; arrays detach and recycle only once
            // the entire slab is empty, with no retained metadata borrow.
            unsafe { types::recycle_slots(slots, self.slots) };
        }
        // SAFETY: The class mutex owns this validated used slot after quarantine release.
        // Count/bitmap checks precede updates; arrays detach and recycle only once the
        // entire slab is empty, with no retained metadata borrow.
        unsafe {
            self.remove_partial(object.slab);
        }
        // SAFETY: The class mutex owns this validated used slot after quarantine release.
        // Count/bitmap checks precede updates; arrays detach and recycle only once the
        // entire slab is empty, with no retained metadata borrow.
        let m = unsafe { &mut *self.meta(object.slab) };
        let bin = m.bin;
        m.reusable_epoch = self.epoch;
        if self.class != 0 && self.empty_bytes + self.slab_size > c::EMPTY_CACHE {
            os::protect_required(self.address(object.slab), self.slab_size, 0);
            os::purge(self.address(object.slab), self.slab_size);
            m.dirty = [0; 4];
            m.canaried = [0; 4];
            m.kind = 3;
            if c::STATS {
                self.slab_allocated -= self.slab_size;
            }
            // SAFETY: The class mutex owns this validated used slot after quarantine release.
            // Count/bitmap checks precede updates; arrays detach and recycle only once
            // the entire slab is empty, with no retained metadata borrow.
            unsafe {
                self.enqueue_free(object.slab);
            }
        } else {
            let head = self.lists(bin).empty;
            // SAFETY: the slab and its disjoint bin are exclusively class-owned.
            let m = unsafe { &mut *self.meta(object.slab) };
            m.kind = 2;
            m.next = head;
            self.lists(bin).empty = object.slab + 1;
            self.empty_bytes += self.slab_size;
        }
    }
    /// Purge every cached empty slab in one permanent bin.
    ///
    /// # Safety
    /// Hold this class lock with metadata access open. `bin` must be zero or a
    /// permanent bin owned by this class, and its empty list plus
    /// `self.empty_bytes` must be consistent and contain no live/held slots.
    unsafe fn trim_lists(&mut self, bin: usize) -> bool {
        let mut trimmed = false;
        while self.lists(bin).empty != 0 {
            let index = self.lists(bin).empty - 1;
            // SAFETY: The class mutex protects this bounds-checked empty list. Empty slabs
            // contain no owned/held objects; the local node borrow expires before queue
            // mutation, and live slabs are never protected or purged.
            let m = unsafe { &mut *self.meta(index) };
            os::protect_required(self.address(index), self.slab_size, 0);
            os::purge(self.address(index), self.slab_size);
            m.dirty = [0; 4];
            m.canaried = [0; 4];
            self.lists(bin).empty = m.next;
            self.empty_bytes -= self.slab_size;
            m.kind = 3;
            if c::STATS {
                self.slab_allocated -= self.slab_size;
            }
            // SAFETY: The class mutex protects this bounds-checked empty list. Empty slabs
            // contain no owned/held objects; the local node borrow expires before queue
            // mutation, and live slabs are never protected or purged.
            unsafe {
                self.enqueue_free(index);
            }
            trimmed = true;
        }
        trimmed
    }
    /// Release one quarantined slot if its slab is permanently retiring.
    ///
    /// # Safety
    /// Hold this class lock with metadata access open. A nonzero `address` must
    /// be an exact slot base currently present in this class's quarantine; its
    /// metadata and backing must remain owned by the class for this operation.
    unsafe fn retire_queued(&mut self, address: usize) -> bool {
        if address == 0 {
            return false;
        }
        if address < self.start || address >= self.start + self.region_size {
            os::fatal("invalid retiring quarantine address");
        }
        let index = self.slab_divisor.divide(address - self.start);
        // SAFETY: the class lock stabilizes this committed slot metadata; meta
        // checks the index before any field is read.
        let m = unsafe { &mut *self.meta(index) };
        if !m.retiring {
            return false;
        }
        let slot = self.size_divisor.divide(
            u32::try_from(address - self.address(index))
                .unwrap_or_else(|_| os::fatal("invalid retiring slot offset")),
        );
        if slot >= self.slots
            || address != self.address(index) + slot * self.size
            || m.quarantined[slot / 64] & (1u64 << (slot % 64)) == 0
        {
            os::fatal("invalid retiring quarantine slot");
        }
        m.quarantined[slot / 64] &= !(1u64 << (slot % 64));
        let object = Object {
            class: self.class,
            slab: index,
            slot,
            base: address,
            usable: if self.class == 0 {
                0
            } else {
                self.size - c::CANARY
            },
            // Quarantine release uses slot geometry and inactive canaries,
            // without reading an allocation's former payload extents.
            requested: 0,
            retained: 0,
            type_handle: m.type_handle,
        };
        // SAFETY: the checked quarantined slot is detached under its class lock;
        // retiring slabs never return any released address to a partial list.
        unsafe { self.release(object) };
        true
    }
    /// Drain quarantined slots that belong to permanently retiring slabs.
    ///
    /// # Safety
    /// Hold this class lock with metadata access open. Quarantine lengths and
    /// entries must describe this initialized class, and
    /// `self.retiring_quarantine` must be set only after a slab began permanent
    /// retirement with queued slots.
    unsafe fn drain_retiring(&mut self) -> bool {
        self.retiring_quarantine = false;
        let mut drained = false;
        for index in 0..self.random_length {
            // SAFETY: the class lock owns this bounded quarantine array and the
            // helper releases only checked entries in permanently retiring slabs.
            if unsafe { self.retire_queued(self.random[index]) } {
                self.random[index] = 0;
                drained = true;
            }
        }
        for index in 0..self.queue_length {
            // SAFETY: identical bounds/ownership apply to this FIFO entry.
            if unsafe { self.retire_queued(self.queue[index]) } {
                self.queue[index] = 0;
                drained = true;
            }
        }
        drained
    }
    /// # Safety
    /// Hold this class lock with metadata open. All list and quarantine entries
    /// must belong to this initialized class; no reclaimed payload is in use.
    pub unsafe fn trim(&mut self) -> bool {
        let drained = if self.retiring_quarantine {
            // SAFETY: trim holds the class lock; only retired dead queue entries
            // are detached, and live/reference-held allocations remain untouched.
            unsafe { self.drain_retiring() }
        } else {
            false
        };
        if self.class == 0 {
            return drained;
        }
        // SAFETY: the class lock owns its list heads; only empty slabs purge.
        let mut trimmed = unsafe { self.trim_lists(0) } || drained;
        let mut bin = self.bins;
        let mut visited = 0;
        while bin != 0 {
            if visited >= types::POOL_BYTES / core::mem::size_of::<types::SlabBin>() {
                os::fatal("cyclic slab type bin list");
            }
            visited += 1;
            // SAFETY: trim_lists validates the bin owner under the class lock;
            // the checked pool extent keeps its immutable registry link live.
            unsafe {
                trimmed |= self.trim_lists(bin);
                bin = (*types::slab_bin_pointer(bin)).next;
            }
        }
        // Purging a whole slab from a slot base is valid only for one-slot
        // slabs. This predicate expresses the invariant independently of sizes.
        if self.slots == 1 {
            for &address in &self.random[..self.random_length] {
                if address != 0 {
                    // SAFETY: trim owns this one-slot quarantine entry; the
                    // helper validates its bounds/state before purge/reset.
                    trimmed |= unsafe { self.purge_quarantined(address) };
                }
            }
            for &address in &self.queue[..self.queue_length] {
                if address != 0 {
                    // SAFETY: trim owns this one-slot FIFO entry under the same lock.
                    trimmed |= unsafe { self.purge_quarantined(address) };
                }
            }
        }
        trimmed
    }
    /// # Safety
    /// Hold this class lock with metadata open. `address` must be the base of
    /// a reclaimed, quarantined one-slot slab with accessible backing.
    unsafe fn purge_quarantined(&self, address: usize) -> bool {
        if self.slots != 1 || address < self.start || address - self.start >= self.region_size {
            os::fatal("invalid quarantined purge address");
        }
        let index = self.slab_divisor.divide(address - self.start);
        if address != self.address(index) {
            os::fatal("unaligned quarantined purge address");
        }
        // SAFETY: the class lock excludes mutation, meta checks committed bounds,
        // and the following bitmap checks establish an actually reclaimed slot.
        let m = unsafe { &mut *self.meta(index) };
        if m.kind != 1 || m.count != 1 || m.used[0] != 1 || m.quarantined[0] != 1 {
            os::fatal("invalid quarantined purge state");
        }
        // SAFETY: this checked sole quarantined slot remains accessible; validate
        // its inactive (or previously purged zero) state before discarding it.
        unsafe { self.check_inactive(m, index, 0, address) };
        if m.quarantine_purged {
            return false;
        }
        os::purge(address, self.slab_size);
        m.canaried = [0; 4];
        m.quarantine_purged = true;
        true
    }
}
pub const fn owner(s: &State, address: usize) -> Option<usize> {
    if address >= s.slab_start && address < s.slab_start + g::SLAB_REGION {
        Some((address - s.slab_start) / g::REAL_CLASS_REGION)
    } else {
        None
    }
}
