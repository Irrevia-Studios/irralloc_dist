//! Guarded mappings, independent live-object table and delayed mapping release.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Table indices are capacity-checked; page/capacity endpoints fit checked reservations, and growth arithmetic uses checked operations."
)]
use crate::{config as c, geometry as g, os, random::Random, references::References, types};
pub const TABLE_BYTES: usize = (g::CLASS_REGION / os::PAGE + os::PAGE - 1) & !(os::PAGE - 1);
#[derive(Clone, Copy)]
pub struct Region {
    pub user: usize,
    pub size: usize,
    pub requested: usize,
    pub base: usize,
    pub length: usize,
    pub capacity: usize,
    pub type_handle: usize,
    pub alignment: usize,
    // Logical extent retained for references, excluding page-rounding padding.
    // Its page-rounded extent is writable until destructive retirement.
    pub retained_size: usize,
    pub references: References,
    privileged: bool,
}
impl Region {
    fn writable(self) -> usize {
        os::page(self.size.max(self.retained_size))
            .unwrap_or_else(|| os::fatal("invalid writable region extent"))
    }
    pub const fn permanent_address(self) -> bool {
        self.privileged
    }
    const ZERO: Self = Self {
        user: 0,
        size: 0,
        requested: 0,
        base: 0,
        length: 0,
        capacity: 0,
        type_handle: 0,
        alignment: 0,
        retained_size: 0,
        references: References::ZERO,
        privileged: false,
    };
}
#[derive(Clone, Copy)]
struct Quarantine {
    base: usize,
    length: usize,
}
pub struct Large {
    tables: [usize; 2],
    current: usize,
    pub capacity: usize,
    pub used: usize,
    occupied: usize,
    random: [Quarantine; c::REGION_QUARANTINE_RANDOM_LENGTH],
    queue: [Quarantine; c::REGION_QUARANTINE_QUEUE_LENGTH],
    queue_index: usize,
    pub rng: Random,
    pub allocated: usize,
}
const fn hash(address: usize) -> usize {
    let mut v = address >> 12;
    v ^= v >> 30;
    v = v.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    v ^= v >> 27;
    v = v.wrapping_mul(0x94d0_49bb_1331_11eb);
    v ^ (v >> 31)
}
impl Large {
    pub fn initialize(&mut self, a: usize, b: usize, source: &mut Random) {
        self.tables = [a, b];
        let max = TABLE_BYTES / core::mem::size_of::<Region>();
        self.capacity = 128.min(1usize << (usize::BITS - 1 - max.leading_zeros()));
        if !os::metadata_rw(
            a,
            os::page(self.capacity * core::mem::size_of::<Region>())
                .unwrap_or_else(|| os::fatal("invalid region table extent")),
        ) {
            os::fatal("failed to commit large table");
        }
        self.rng.derive(source);
    }
    fn entry(&self, index: usize) -> *mut Region {
        if !self.capacity.is_power_of_two()
            || index >= self.capacity
            || self.capacity > TABLE_BYTES / core::mem::size_of::<Region>()
        {
            os::fatal("invalid large table index")
        }
        let address = self.tables[self.current]
            .checked_add(index * core::mem::size_of::<Region>())
            .unwrap_or_else(|| os::fatal("large table address overflow"));
        os::pointer::<Region>(address)
    }
    /// Find an exact base in the active large-allocation table.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. The active table must be
    /// initialized and committed for `self.capacity`; no table mutation may run
    /// concurrently with this traversal.
    pub unsafe fn find(&self, address: usize) -> Option<usize> {
        // Zero and one encode empty and deleted entries, never live objects.
        // Reject them before comparing addresses with table contents.
        if address <= 1 {
            return None;
        }
        let mut index = hash(address) & (self.capacity - 1);
        for _ in 0..self.capacity {
            // SAFETY: The ownership mutex and metadata-access scope are held; entry() bounds the
            // index and table extent, and the selected table was committed before use.
            let user = unsafe { (*self.entry(index)).user };
            if user == 0 {
                return None;
            }
            if user == address {
                return Some(index);
            }
            index = (index + 1) & (self.capacity - 1);
        }
        None
    }
    /// Resolve a numeric address to its containing retained large allocation.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. The active table must
    /// remain initialized and stable. The returned base does not itself prove
    /// that the caller owns or retains the allocation.
    pub unsafe fn containing(&self, address: usize) -> Option<usize> {
        // SAFETY: the region lock stabilizes all entries; find/entry bound every
        // metadata access. No application pointer is dereferenced by this search.
        if unsafe { self.find(address) }.is_some() {
            return Some(address);
        }
        for index in 0..self.capacity {
            // SAFETY: entry checks this loop-bounded initialized table slot.
            let region = unsafe { self.entry(index).read() };
            // Shrinking an allocation with references retains its usable tail.
            // Those references must still resolve after the logical size changes,
            // including after owner retirement. Page padding is never usable.
            if region.user > 1
                && address >= region.user
                && address - region.user < region.retained_size
            {
                return Some(region.user);
            }
        }
        None
    }
    /// Check active and quarantined mappings for a numeric address.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. Active-table entries
    /// and quarantine arrays must remain stable for the traversal.
    pub unsafe fn tracks(&self, address: usize) -> bool {
        // SAFETY: the region lock stabilizes its initialized ownership table.
        if unsafe { self.find(address) }.is_some() {
            return true;
        }
        self.random.iter().chain(&self.queue).any(|entry| {
            entry.base != 0 && address >= entry.base && address - entry.base < entry.length
        })
    }
    /// Copy one live owner entry after checking its ownership state.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. `address` must be an
    /// exact registered base retained by its live owner, and the returned copy
    /// may authorize operations only within this uninterrupted lock scope.
    pub unsafe fn lookup(&self, address: usize) -> Region {
        // SAFETY: The held region mutex keeps the validated registered entry stable; the returned
        // Region is a copy and owner-state checks follow.
        let region = unsafe { self.lookup_reference(address) };
        region.references.check_owned();
        region
    }
    /// Copy a registered entry without requiring a live owner state.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. `address` must be an
    /// exact registered base retained by an owner, counted reference, or resize
    /// admission. Keep the returned snapshot within this lock scope.
    pub unsafe fn lookup_reference(&self, address: usize) -> Region {
        // SAFETY: the caller retains the registered allocation under this
        // region lock and metadata scope. Only the copied region escapes.
        unsafe { self.lookup_reference_entry(address) }.1
    }
    /// Copy a validated entry together with its current table index.
    ///
    /// # Safety
    /// Hold the region mutex with metadata open over the initialized table.
    /// `address` must be an exact registered base retained by an owner, counted
    /// reference or resize admission. Keep both results in this uninterrupted
    /// operation without rehashing, removing or replacing the entry. Revalidate
    /// ownership/reference state after changing it before authorizing release.
    unsafe fn lookup_reference_entry(&self, address: usize) -> (usize, Region) {
        // SAFETY: find rejects absent/sentinel addresses under the region mutex; entry() bounds
        // this index within the committed active table.
        let i = unsafe { self.find(address) }
            .unwrap_or_else(|| os::fatal("invalid allocation pointer"));
        // SAFETY: find rejects absent/sentinel addresses under the region mutex; entry() bounds
        // this index within the committed active table.
        let region = unsafe { self.entry(i).read() };
        if region.requested > region.retained_size
            || region.retained_size > region.capacity
            || region.writable() > region.capacity
        {
            os::fatal("invalid large allocation extent");
        }
        if !region.references.cleared() {
            // SAFETY: this registered retained region remains accessible under
            // its owning lock. The rounded writable end is mapped; all legal
            // owner/reference payloads end at or before retained_size.
            unsafe {
                crate::padding::check(
                    region.user,
                    region.retained_size,
                    region.writable(),
                    region.type_handle,
                );
            };
        }
        (i, region)
    }
    /// Mark an owned large allocation as undergoing a moving resize.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open and an active resize
    /// admission. `address` must be the exact live base owned by the mover.
    pub unsafe fn begin_resize(&mut self, address: usize) {
        // SAFETY: The held region mutex protects this registered entry. Its count/state is
        // initialized; admission pins the operation before this busy flag is installed.
        let at = unsafe { self.find(address) }.unwrap_or_else(|| os::fatal("invalid realloc"));
        // SAFETY: The held region mutex protects this registered entry. Its count/state is
        // initialized; admission pins the operation before this busy flag is installed.
        unsafe { (*self.entry(at)).references.begin_resize() };
    }
    /// Complete a previously admitted moving resize.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open and the same resize
    /// admission that called [`Self::begin_resize`]. `address` must remain the
    /// registered busy base. If `retire` is true, the mover relinquishes its old
    /// owner after clearing the busy state.
    pub unsafe fn finish_resize(&mut self, address: usize, retire: bool) {
        // SAFETY: The mover retains admission and the busy flag; the region mutex serializes
        // completion and reference updates, and retirement follows clearing the flag.
        let at = unsafe { self.find(address) }.unwrap_or_else(|| os::fatal("invalid realloc"));
        // SAFETY: The mover retains admission and the busy flag; the region mutex serializes
        // completion and reference updates, and retirement follows clearing the flag.
        unsafe { (*self.entry(at)).references.end_resize() };
        // SAFETY: the same lock/admission retain this registered entry after
        // ending the busy state, without an intervening table mutation.
        let region = unsafe { self.entry(at).read() };
        if !region.references.has_extra() && region.retained_size > region.requested {
            // SAFETY: this idle owner is the only remaining payload user.
            if !unsafe { self.resize_in_mapping(address, region.size, region.requested) } {
                os::fatal("failed to release resized allocation padding");
            }
        }
        if retire {
            // SAFETY: The mover retains admission and the busy flag; the region mutex serializes
            // completion and reference updates, and retirement follows clearing the flag.
            unsafe { self.free_inner(address, None, None, false) };
        }
    }
    /// Update a count for an exact retained large-allocation base.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. The caller must retain
    /// `address` through an owner or counted reference; decrementing additionally
    /// requires ownership of the count being released.
    pub unsafe fn reference(&mut self, address: usize, expected: types::Expected, increment: bool) {
        // SAFETY: the caller holds the region lock; reference_at validates the
        // registered base before reading its permanent type and reference state.
        unsafe { self.reference_at(address, address, expected, increment) };
    }
    /// Update a count through a retained interior address.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. `base` must be an exact
    /// registered allocation base, and `address` must lie in its retained usable
    /// extent (or equal the base for zero-size storage). The caller owns an owner
    /// or count for acquisition and the exact count being released for decrement.
    pub unsafe fn reference_at(
        &mut self,
        base: usize,
        address: usize,
        expected: types::Expected,
        increment: bool,
    ) {
        // SAFETY: the held region lock retains this exact registered base and
        // checks initialized padding before a final count can reclaim it.
        let (at, current) = unsafe { self.lookup_reference_entry(base) };
        if address != base && (address < base || address - base >= current.retained_size) {
            os::fatal("invalid large reference interior");
        }
        let pointer = self.entry(at);
        // SAFETY: find validates a registered entry under the region mutex. Its permanent type
        // handle is checked before counter mutation; only final retired release can
        // reclaim the copied mapping.
        unsafe {
            types::check_reference(expected, (*pointer).type_handle, increment, address != base);
        };
        if increment {
            // SAFETY: find validates a registered entry under the region mutex. Its permanent
            // type handle is checked before counter mutation; only final retired release
            // can reclaim the copied mapping.
            unsafe { (*pointer).references.increment() };
        // SAFETY: find validates a registered entry under the region mutex. Its permanent type
        // handle is checked before counter mutation; only final retired release can
        // reclaim the copied mapping.
        } else if unsafe { (*pointer).references.decrement() } {
            // SAFETY: find validates a registered entry under the region mutex. Its permanent
            // type handle is checked before counter mutation; only final retired release
            // can reclaim the copied mapping.
            let region = unsafe { pointer.read() };
            // SAFETY: find validates a registered entry under the region mutex. Its permanent
            // type handle is checked before counter mutation; only final retired release
            // can reclaim the copied mapping.
            unsafe { self.reclaim(at, region, false) };
        } else {
            // SAFETY: the same lock retains this registered entry after the
            // decrement, with no table mutation or surviving entry borrow.
            let region = unsafe { pointer.read() };
            if !region.references.has_extra()
                && !region.references.retired()
                && !region.references.compiler_managed()
                && !region.references.resizing()
                && region.retained_size > region.requested
            {
                // SAFETY: the final extra reference relinquished the old tail;
                // the live idle owner retains its current logical request.
                if !unsafe { self.resize_in_mapping(base, region.size, region.requested) } {
                    os::fatal("failed to release retained allocation padding");
                }
            }
        }
    }
    /// Rehash the active table, growing it when required.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. Both table reservations
    /// must be initialized allocator metadata, and no entry pointer or snapshot
    /// may survive the table switch.
    unsafe fn grow(&mut self) -> bool {
        let maximum = TABLE_BYTES / core::mem::size_of::<Region>();
        let capacity = if self.used * 4 < self.capacity * 2 || self.capacity * 2 > maximum {
            if self.used * 4 >= self.capacity * 3 {
                os::set_errno(os::ENOMEM);
                os::allocation_failure(2);
                return false;
            }
            self.capacity
        } else {
            self.capacity * 2
        };
        let size = capacity * core::mem::size_of::<Region>();
        if size > TABLE_BYTES {
            os::set_errno(os::ENOMEM);
            return false;
        }
        let other = 1 - self.current;
        let bytes = os::page(size).unwrap_or_else(|| os::fatal("invalid region table extent"));
        if !os::metadata_rw(self.tables[other], bytes) {
            return false;
        }
        for i in 0..self.capacity {
            // SAFETY: The region mutex excludes table readers/writers. entry() bounds the old
            // table; the alternate table is committed and zero-filled, at is masked to
            // its checked power-of-two capacity, and no references survive revoking the
            // old table.
            let value = unsafe { self.entry(i).read() };
            if value.user <= 1 {
                continue;
            }
            let mut at = hash(value.user) & (capacity - 1);
            let output = os::pointer::<Region>(self.tables[other]);
            // SAFETY: The region mutex excludes table readers/writers. entry() bounds the old
            // table; the alternate table is committed and zero-filled, at is masked to
            // its checked power-of-two capacity, and no references survive revoking the
            // old table.
            while unsafe { (*output.add(at)).user } != 0 {
                at = (at + 1) & (capacity - 1);
            }
            // SAFETY: The region mutex excludes table readers/writers. entry() bounds the old
            // table; the alternate table is committed and zero-filled, at is masked to
            // its checked power-of-two capacity, and no references survive revoking the
            // old table.
            unsafe {
                output.add(at).write(value);
            }
        }
        let old_bytes = os::page(self.capacity * core::mem::size_of::<Region>())
            .unwrap_or_else(|| os::fatal("invalid region table extent"));
        os::protect_required(self.tables[self.current], old_bytes, 0);
        os::purge(self.tables[self.current], old_bytes);
        self.current = other;
        self.capacity = capacity;
        self.occupied = self.used;
        true
    }
    /// Ensure that the active table has room for one insertion.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open over an initialized table.
    /// No table snapshot may escape a possible rehash.
    unsafe fn prepare(&mut self) -> bool {
        // SAFETY: The region mutex excludes table users while grow commits and rehashes a bounded
        // alternate table.
        self.occupied * 4 < self.capacity * 3 || unsafe { self.grow() }
    }
    /// Publish one completely initialized large-allocation entry.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open after [`Self::prepare`]
    /// has provided capacity. `region` must describe a live owned mapping with a
    /// unique exact base, valid geometry, and initialized reference state.
    unsafe fn insert(&mut self, region: Region) {
        let mut at = hash(region.user) & (self.capacity - 1);
        // SAFETY: prepare leaves an empty/tombstone slot below the bounded load limit; entry()
        // validates each masked index and the region mutex excludes conflicting
        // publication.
        while unsafe { (*self.entry(at)).user } > 1 {
            at = (at + 1) & (self.capacity - 1);
        }
        // SAFETY: prepare leaves an empty/tombstone slot below the bounded load limit; entry()
        // validates each masked index and the region mutex excludes conflicting
        // publication.
        if unsafe { (*self.entry(at)).user } == 0 {
            self.occupied += 1;
        }
        // SAFETY: prepare leaves an empty/tombstone slot below the bounded load limit; entry()
        // validates each masked index and the region mutex excludes conflicting
        // publication.
        unsafe {
            self.entry(at).write(region);
        }
        self.used += 1;
        if c::STATS {
            self.allocated += region.size;
        }
    }
    /// Remove one exact live entry and leave a table tombstone.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open and final authority over
    /// `address`. `at` must be its validated live index in this same table,
    /// without an intervening rehash, removal or replacement. No operation may
    /// subsequently use the removed entry.
    unsafe fn remove(&mut self, at: usize, address: usize) -> Region {
        // SAFETY: The region mutex keeps the found live entry stable; entry() checks the
        // committed extent and no table references survive writing its tombstone.
        let region = unsafe { self.entry(at).read() };
        if address <= 1 || region.user != address {
            os::fatal("invalid free");
        }
        // SAFETY: The region mutex keeps the found live entry stable; entry() checks the
        // committed extent and no table references survive writing its tombstone.
        unsafe {
            self.entry(at).write(Region {
                user: 1,
                ..Region::ZERO
            });
        }
        self.used -= 1;
        if c::STATS {
            self.allocated -= region.size;
        }
        region
    }
    /// Allocate and register a guarded large mapping.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. `size` must be a valid
    /// large-size result, `alignment` a nonzero power of two, and `type_handle`
    /// zero or a permanent interned record. The table must be initialized, and
    /// `requested <= size` is the exact caller-accessible byte extent.
    pub unsafe fn allocate(
        &mut self,
        size: usize,
        alignment: usize,
        type_handle: usize,
        requested: usize,
    ) -> Option<usize> {
        if requested > size {
            os::fatal("invalid large request extent");
        }
        let privileged = crate::runtime::privileged();
        // SAFETY: The region mutex protects table capacity and publication; checked
        // alignment/guard arithmetic keeps the initialized Region inside the successful
        // reserved mapping.
        if !unsafe { self.prepare() } {
            return None;
        }
        let guard = (self.rng.uniform(size / os::PAGE / c::GUARD_SIZE_DIVISOR) + 1) * os::PAGE;
        let alignment = alignment.max(os::PAGE);
        let physical = os::page(size)?;
        let needed = physical
            .checked_add(alignment - os::PAGE)?
            .checked_add(guard.checked_mul(2)?)?;
        let raw = os::reserve(needed, &mut self.rng)?;
        let Some(user) = os::round(raw + guard, alignment) else {
            os::unmap(raw, needed);
            return None;
        };
        if !os::protect(user, physical, os::RW) {
            os::unmap(raw, needed);
            return None;
        }
        let base = user - guard;
        let length = physical + guard * 2;
        os::unmap(raw, base - raw);
        os::unmap(base + length, raw + needed - base - length);
        os::install_guard(base, guard);
        os::install_guard(user + physical, guard);
        os::label(base, length, b"irralloc large\0");
        // SAFETY: The region mutex protects table capacity and publication; checked
        // alignment/guard arithmetic keeps the initialized Region inside the successful
        // reserved mapping.
        unsafe {
            self.insert(Region {
                user,
                size,
                requested,
                base,
                length,
                capacity: physical,
                type_handle,
                alignment,
                retained_size: requested,
                references: References::initial(types::compiler_managed(type_handle)),
                privileged,
            });
        }
        if privileged {
            crate::runtime::allocated(length);
        }
        Some(user)
    }
    /// Release an explicitly owned large allocation.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. `address` must be the
    /// exact live base owned by the caller. Optional type and size values must
    /// describe that same allocation.
    pub unsafe fn free(
        &mut self,
        address: usize,
        expected_type: Option<types::Expected>,
        expected_size: Option<usize>,
    ) {
        // SAFETY: the region lock holds the validated original owner. Only
        // external free uses this allowance-bypassing entry.
        unsafe { self.free_inner(address, expected_type, expected_size, true) };
    }
    /// Retire or reclaim one owned large allocation.
    ///
    /// # Safety
    /// Hold the region mutex with metadata access open. `address` must be the
    /// exact live owned base; optional expectations must describe it. A false
    /// `explicit` value is reserved for an admitted allocator operation that
    /// must not consume an unsafe allowance.
    unsafe fn free_inner(
        &mut self,
        address: usize,
        expected_type: Option<types::Expected>,
        expected_size: Option<usize>,
        explicit: bool,
    ) {
        // SAFETY: The region mutex protects the registered owner and immutable type handle.
        // Size/type checks precede retirement; retained references prevent reclaim,
        // otherwise the copied region is exclusively reclaimable.
        let (at, region) = unsafe { self.lookup_reference_entry(address) };
        region.references.check_owned();
        if explicit || expected_type.is_some() {
            let identity = expected_type.unwrap_or(types::Expected::GENERIC);
            // SAFETY: The region mutex protects the registered owner and immutable type handle.
            // Size/type checks precede retirement; retained references prevent reclaim,
            // otherwise the copied region is exclusively reclaimable.
            unsafe {
                types::check(identity, region.type_handle);
            }
        }
        if expected_size.is_some_and(|n| g::large_size(n) != Some(region.size)) {
            os::fatal("sized deallocation mismatch (large)");
        }
        // SAFETY: The region mutex protects the registered owner and immutable type handle.
        // Size/type checks precede retirement; retained references prevent reclaim,
        // otherwise the copied region is exclusively reclaimable.
        // SAFETY: the allocation lock retains this immutable original record.
        if !(unsafe { types::uncounted(region.type_handle) }
            || (explicit && crate::interop::force_free(address)))
            // SAFETY: the held region mutex retains this found, committed entry
            // and serializes owner retirement with reference changes.
            && unsafe { (*self.entry(at)).references.retire() }
        {
            // SAFETY: the registered region is stable under its mutex; retained
            // references prevent removal and the old writable extent is checked.
            unsafe {
                let pointer = self.entry(at);
                if crate::runtime::zero_retired() && !(*pointer).references.compiler_managed() {
                    core::ptr::write_bytes(os::ptr(region.user), 0, region.retained_size);
                    os::protect_required(region.user, region.capacity, 0);
                    os::purge(region.user, region.capacity);
                    (*pointer).references.mark_cleared();
                }
            }
            return;
        }
        // SAFETY: The region mutex protects the registered owner and immutable type handle.
        // Size/type checks precede retirement; retained references prevent reclaim,
        // otherwise the copied region is exclusively reclaimable.
        unsafe { self.reclaim(at, region, explicit) };
    }
    /// # Safety
    /// Hold the owning allocation lock with metadata open and final reclamation
    /// authority for this validated allocation. `at` must be its current table
    /// index with no intervening rehash, removal or replacement.
    /// `permissions_checked` may be true only after this same locked operation
    /// evaluated `force_free`; registration for this allocation takes the same
    /// lock and cannot intervene.
    unsafe fn reclaim(&mut self, at: usize, region: Region, permissions_checked: bool) {
        if !permissions_checked {
            let _allowance = crate::interop::force_free(region.user);
        }
        let address = region.user;
        if region.privileged {
            os::protect_required(region.user, region.capacity, 0);
            os::purge(region.user, region.capacity);
            // SAFETY: final release owns the registered region. Remove only its
            // live table entry; retain the inaccessible reservation permanently.
            unsafe { self.remove(at, address) };
            crate::runtime::retired(region.length);
            return;
        }
        // Establish required protection before dropping ownership metadata.
        let quarantine = (c::REGION_QUARANTINE_RANDOM_LENGTH != 0
            || c::REGION_QUARANTINE_QUEUE_LENGTH != 0)
            && region.size < c::REGION_QUARANTINE_SKIP_THRESHOLD;
        if quarantine {
            os::protect_required(region.user, region.capacity, 0);
            os::purge(region.user, region.capacity);
        }
        // SAFETY: The region mutex holds this validated registered region and its final release;
        // protection is established before removing ownership and no table reference
        // crosses the update.
        unsafe {
            self.remove(at, address);
        }
        if !quarantine {
            crate::interop::forget_range(region.base, region.length);
            os::unmap(region.base, region.length);
            return;
        }
        let mut target = Quarantine {
            base: region.base,
            length: region.length,
        };
        if c::REGION_QUARANTINE_RANDOM_LENGTH != 0 {
            let at = self.rng.uniform(c::REGION_QUARANTINE_RANDOM_LENGTH);
            core::mem::swap(&mut target, &mut self.random[at]);
            if target.base == 0 {
                return;
            }
        }
        if c::REGION_QUARANTINE_QUEUE_LENGTH != 0 {
            core::mem::swap(&mut target, &mut self.queue[self.queue_index]);
            self.queue_index = (self.queue_index + 1) % c::REGION_QUARANTINE_QUEUE_LENGTH;
            if target.base == 0 {
                return;
            }
        }
        crate::interop::forget_range(target.base, target.length);
        os::unmap(target.base, target.length);
    }
    /// # Safety
    /// Hold the region lock with metadata open and exclusive owner authority
    /// over this live base. `size` must be a valid rounded allocation size and
    /// `requested <= size` the new exact caller-accessible extent.
    pub unsafe fn resize_in_mapping(
        &mut self,
        address: usize,
        size: usize,
        requested: usize,
    ) -> bool {
        // SAFETY: The region mutex protects the found live owner and validated capacity. New
        // writable bounds stay within its reservation; referenced tails are retained.
        let at = unsafe { self.find(address) }.unwrap_or_else(|| os::fatal("invalid realloc"));
        // SAFETY: The region mutex protects the found live owner and validated capacity. New
        // writable bounds stay within its reservation; referenced tails are retained.
        let region = unsafe { &mut *self.entry(at) };
        if requested > size {
            os::fatal("invalid large resize request");
        }
        let retained_size = region.retained_size;
        let retained = if region.references.has_extra() {
            retained_size.max(requested)
        } else {
            requested
        };
        let Some(physical) = os::page(size.max(retained)).filter(|&n| n <= region.capacity) else {
            return false;
        };
        let writable = region.writable();
        if physical > writable && !os::protect(address + writable, physical - writable, os::RW) {
            // Linux may have changed earlier VMAs before returning ENOMEM.
            // This tail was inaccessible before growth and remains owned;
            // restore it before reporting failure without changing its size.
            os::protect_required(address + writable, physical - writable, 0);
            return false;
        }
        if retained < retained_size {
            // SAFETY: this lock exclusively owns the tail relinquished by the
            // owner/final reference. It remains accessible until protection below.
            unsafe {
                core::ptr::write_bytes(os::ptr(address + retained), 0, retained_size - retained);
            };
        }
        if physical < writable {
            os::protect_required(address + physical, writable - physical, 0);
            os::purge(address + physical, writable - physical);
        }
        region.retained_size = retained;
        region.requested = requested;
        if region.retained_size != retained_size {
            // Allowance lookup can outlive the live table entry, and permanent
            // addresses retain an identity even after every token is revoked.
            crate::interop::update_extent(address, region.retained_size, region.privileged);
        }
        if c::STATS {
            self.allocated = self.allocated - region.size + size;
        }
        region.size = size;
        true
    }
}
