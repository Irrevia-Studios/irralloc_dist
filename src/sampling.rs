//! Bounded sampled pages with inaccessible neighbors and a protected free FIFO.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Membership and live status are checked before subtracting addresses; fixed arrays and page geometry bound every slot and FIFO offset."
)]
use crate::{config as c, geometry as g, os, random::Random, references::References, types};

#[derive(Clone, Copy)]
pub struct Sample {
    pub user: usize,
    pub class: usize,
    pub type_handle: usize,
    pub requested: usize,
    pub retained: usize,
    canary: u64,
    // 0: never used, 1: live, 2: protected quarantine, 3: reusable,
    // 4: permanently retired privileged address.
    status: usize,
    references: References,
    privileged: bool,
}
impl Sample {
    const fn reusable_for(&self, handle: usize) -> bool {
        self.status == 0 || (self.status == 3 && self.type_handle == handle)
    }
    pub const fn capacity(self) -> usize {
        g::SIZES[self.class] - c::CANARY
    }
}
pub struct Samples {
    base: usize,
    slots: [Sample; c::GUARDED_SLOTS],
    queue: [usize; c::GUARDED_QUARANTINE_LENGTH],
    queue_index: usize,
    pub rng: Random,
    pub allocated: usize,
    pub mapped: usize,
}
#[allow(
    clippy::unnecessary_min_or_max,
    reason = "Minimum divisors keep disabled zero-length configurations compilable."
)]
impl Samples {
    const fn page(&self, index: usize) -> usize {
        self.base + index * 3 * os::PAGE + os::PAGE
    }
    pub const fn contains(&self, address: usize) -> bool {
        self.base != 0
            && address >= self.base
            && address < self.base + c::GUARDED_SLOTS * 3 * os::PAGE
    }
    /// # Safety
    /// Hold the sampling lock with metadata open. `class` must index the
    /// compiled geometry, `alignment` must be a nonzero power of two, and
    /// `handle` must be zero or a permanent interned type/entry record. The
    /// requested extent must fit the selected class excluding its canary.
    pub unsafe fn allocate(
        &mut self,
        class: usize,
        alignment: usize,
        handle: usize,
        requested: usize,
    ) -> Option<usize> {
        let privileged = crate::runtime::privileged();
        if (c::GUARDED_SAMPLE_RATE == 0 && !crate::runtime::force_guard())
            || c::GUARDED_SLOTS == 0
            || class == 0
            || g::SIZES[class] > os::PAGE
            || alignment > os::PAGE
        {
            return None;
        }
        // Once used, a sampled page is permanently type-owned. Choose a
        // uniform rank among eligible pages, retaining that ownership and the
        // typed-slab fallback when no eligible page remains.
        let available = self
            .slots
            .iter()
            .filter(|sample| sample.reusable_for(handle))
            .count();
        if available == 0 {
            return None;
        }
        let rank = self.rng.uniform(available);
        let index = self
            .slots
            .iter()
            .enumerate()
            .filter(|&(_, sample)| sample.reusable_for(handle))
            .nth(rank)?
            .0;
        if self.base == 0 {
            self.base = os::reserve(c::GUARDED_SLOTS * 3 * os::PAGE, &mut self.rng)?;
            for (i, _) in self.slots.iter().enumerate() {
                let page = self.page(i);
                os::install_guard(page - os::PAGE, os::PAGE);
                os::install_guard(page + os::PAGE, os::PAGE);
            }
        }
        let page = self.page(index);
        if !os::protect(page, os::PAGE, os::RW) {
            return None;
        }
        let size = g::SIZES[class];
        if requested > size - c::CANARY {
            os::fatal("invalid sampled request extent");
        }
        let right = self.rng.uniform(2) != 0;
        let user = page
            + if right {
                (os::PAGE - size) & !(alignment.max(16) - 1)
            } else {
                0
            };
        let canary = crate::state::get()
            .canaries
            .value(user, handle, self.rng.u64(), true);
        if c::CANARY != 0 {
            // SAFETY: The sampling mutex owns this committed page exclusively; validated
            // class/alignment geometry places the unaligned canary write inside the page
            // before returning the allocation.
            unsafe {
                os::pointer::<u64>(user + size - c::CANARY).write_unaligned(canary);
            }
        }
        self.slots[index] = Sample {
            user,
            class,
            type_handle: handle,
            requested,
            retained: requested,
            canary,
            status: 1,
            references: References::initial(
                // SAFETY: the locked page retains the original permanent record.
                unsafe { types::compiler_managed(handle) },
            ),
            privileged,
        };
        if self.slots[index].privileged {
            crate::runtime::allocated(os::PAGE * 3);
        }
        if c::STATS {
            self.allocated += size;
            self.mapped += os::PAGE;
        }
        Some(user)
    }
    /// # Safety
    /// Hold the sampling mutex with metadata open. The input must name storage
    /// retained by the caller's owner; use checked query/reference paths for
    /// held retirement. Keep the returned snapshot in this lock scope.
    pub unsafe fn lookup(&mut self, address: usize, interior: bool) -> Sample {
        // SAFETY: The sampling mutex keeps the registered live slot stable; lookup_inner
        // validates membership, usable bounds and canary before owner-state checks.
        let sample = unsafe { self.lookup_inner(address, interior) };
        sample.references.check_owned();
        sample
    }
    /// # Safety
    /// Hold the sampling mutex with metadata open. Managed input must have an
    /// owner or counted reference; membership cannot establish lifetime. Keep
    /// the returned snapshot in this uninterrupted lock scope.
    pub unsafe fn reference_candidate(&mut self, address: usize) -> Option<Sample> {
        if !self.contains(address) {
            return None;
        }
        let sample = self.slots[(address - self.base) / (3 * os::PAGE)];
        if sample.status != 1
            || address < sample.user
            || (address != sample.user && address - sample.user >= sample.retained)
        {
            return None;
        }
        // SAFETY: the sampling lock retains a live slot; checked lookup validates
        // its usable bounds without reading cleared/protected retired storage.
        Some(unsafe { self.lookup_inner(address, true) })
    }
    /// # Safety
    /// Hold the sampling mutex with metadata open and retain the input through
    /// ownership or a counted reference. Its RNG may advance under this lock;
    /// the returned snapshot cannot authorize operations after unlocking.
    pub unsafe fn lookup_query(&mut self, address: usize, interior: bool) -> Sample {
        // SAFETY: The sampling mutex keeps the registered slot stable; lookup_inner retains
        // membership, usable bounds, live status and canary checks while permitting
        // reference-held retirement.
        let sample = unsafe { self.lookup_inner(address, interior) };
        if interior && address - sample.user > sample.requested {
            os::fatal("invalid sampled query (padding)");
        }
        sample
    }
    /// # Safety
    /// Hold the sampling mutex with metadata open. Retain managed storage by
    /// ownership, a counted reference or an admitted resize. No snapshot may
    /// cross a slot transition or lock release.
    unsafe fn lookup_inner(&mut self, address: usize, interior: bool) -> Sample {
        if !self.contains(address) {
            os::fatal("invalid sampled allocation pointer")
        }
        let index = (address - self.base) / (3 * os::PAGE);
        let sample = self.slots[index];
        if sample.status != 1
            || address < sample.user
            || address > sample.user + sample.retained
            || (!interior && address != sample.user)
        {
            os::fatal("invalid sampled allocation pointer");
        }
        if sample.requested > sample.retained || sample.retained > sample.capacity() {
            os::fatal("invalid sampled allocation extent");
        }
        if !sample.references.cleared() {
            // SAFETY: the locked live sample retains accessible initialized
            // backing. Retained bytes include every payload alias and the
            // checked padding ends before its reserved canary.
            unsafe {
                crate::padding::check(
                    sample.user,
                    sample.retained,
                    sample.capacity(),
                    sample.type_handle,
                );
            };
        }
        if c::CANARY != 0
            && address == sample.user
            && !sample.references.cleared()
            // SAFETY: the sampling mutex stabilizes this validated page and
            // its permanent original type/entry owner across every reuse.
            && unsafe { types::active_canary_required(sample.type_handle, &mut self.rng) }
            // SAFETY: Membership, live status and exact-base checks establish a currently
            // writable allocation; the class-bounded unaligned canary read remains inside
            // its owned page.
            && unsafe {
                os::ptr(sample.user + sample.capacity())
                    .cast::<u64>()
                    .read_unaligned()
            } != sample.canary
        {
            os::fatal("canary corrupted");
        }
        sample
    }
    /// # Safety
    /// Hold the sampling mutex with metadata open. `sample` must be the live
    /// owned snapshot from lookup under this same uninterrupted lock. The new
    /// request must fit its capacity and no payload access may race resizing.
    pub unsafe fn resize_in_place(&mut self, sample: Sample, requested: usize) {
        // SAFETY: the current lookup retains this exact sample under its lock;
        // extra references require preserving the old caller-accessible tail.
        unsafe { self.resize_padding(sample, requested, sample.references.has_extra()) };
    }
    /// # Safety
    /// Hold the sampling mutex over this current accessible sample. Exclusive
    /// padding ownership must include any tail relinquished by `retain = false`.
    unsafe fn resize_padding(&mut self, sample: Sample, requested: usize, retain: bool) {
        if requested > sample.capacity() {
            os::fatal("invalid sampled resize extent");
        }
        let retained = if retain {
            sample.retained.max(requested)
        } else {
            requested
        };
        if retained < sample.retained {
            // SAFETY: the exclusive owner or final extra reference relinquished
            // precisely these initialized bytes under the same sampling lock.
            unsafe {
                core::ptr::write_bytes(
                    os::ptr(sample.user + retained),
                    0,
                    sample.retained - retained,
                );
            };
        }
        let index = (sample.user - self.base) / (3 * os::PAGE);
        self.slots[index].requested = requested;
        self.slots[index].retained = retained;
        if retained != sample.retained {
            crate::interop::update_extent(sample.user, retained, false);
        }
    }
    /// Mark an owned sampled allocation as undergoing a moving resize.
    ///
    /// # Safety
    /// Hold the sampling mutex with metadata access open and an active resize
    /// admission. `address` must be the exact live base owned by the mover.
    pub unsafe fn begin_resize(&mut self, address: usize) {
        // SAFETY: Under the sampling mutex the owner lookup validates this live slot; the
        // admitted mover pins it before releasing the lock.
        let sample = unsafe { self.lookup(address, false) };
        let index = (sample.user - self.base) / (3 * os::PAGE);
        self.slots[index].references.begin_resize();
    }
    /// Complete a previously admitted sampled-allocation resize.
    ///
    /// # Safety
    /// Hold the sampling mutex with metadata access open and the same admission
    /// that called [`Self::begin_resize`]. `address` must remain the registered
    /// busy base; `retire` transfers final authority over its old owner.
    pub unsafe fn finish_resize(&mut self, address: usize, retire: bool) {
        // SAFETY: Admission pins this live busy slot until completion; the sampling mutex
        // serializes reference updates and only clearing busy permits retirement.
        let sample = unsafe { self.lookup_inner(address, false) };
        let index = (sample.user - self.base) / (3 * os::PAGE);
        self.slots[index].references.end_resize();
        if !sample.references.has_extra() && sample.retained > sample.requested {
            // SAFETY: admission and this lock retain the owner after clearing
            // busy state, with no extra reference retaining its former tail.
            unsafe { self.resize_padding(sample, sample.requested, false) };
        }
        if retire {
            // SAFETY: Admission pins this live busy slot until completion; the sampling mutex
            // serializes reference updates and only clearing busy permits retirement.
            unsafe { self.free_inner(address, None, None, false) };
        }
    }
    /// Update a reference count for a retained sampled allocation.
    ///
    /// # Safety
    /// Hold the sampling mutex with metadata access open. `address` must be the
    /// base or usable interior of storage retained by an owner or count;
    /// decrementing additionally requires ownership of the count being released.
    pub unsafe fn reference(&mut self, address: usize, expected: types::Expected, increment: bool) {
        // SAFETY: The sampling mutex serializes a validated registered slot and its permanent
        // type identity; only a final retired decrement permits reclaiming its page.
        let sample = unsafe { self.lookup_inner(address, true) };
        if address != sample.user && address - sample.user >= sample.retained {
            os::fatal("invalid sampled reference interior");
        }
        if address != sample.user {
            // SAFETY: the interior lookup established this registered page
            // under the same lock. Its exact base still needs a canary check.
            unsafe { self.lookup_inner(sample.user, false) };
        }
        // SAFETY: The sampling mutex serializes a validated registered slot and its permanent
        // type identity; only a final retired decrement permits reclaiming its page.
        unsafe {
            types::check_reference(
                expected,
                sample.type_handle,
                increment,
                address != sample.user,
            );
        };
        let index = (sample.user - self.base) / (3 * os::PAGE);
        if increment {
            self.slots[index].references.increment();
        } else if self.slots[index].references.decrement() {
            // SAFETY: The sampling mutex serializes a validated registered slot and its permanent
            // type identity; only a final retired decrement permits reclaiming its page.
            unsafe { self.reclaim(sample, false) };
        } else if !self.slots[index].references.has_extra()
            && !self.slots[index].references.retired()
            && !self.slots[index].references.compiler_managed()
            && !self.slots[index].references.resizing()
            && sample.retained > sample.requested
        {
            // SAFETY: this same locked decrement released the final extra
            // reference, leaving the live idle owner as the only payload user.
            unsafe { self.resize_padding(sample, sample.requested, false) };
        }
    }
    /// Release an explicitly owned sampled allocation.
    ///
    /// # Safety
    /// Hold the sampling mutex with metadata access open. `address` must be the
    /// exact live base owned by the caller, and optional type/size expectations
    /// must describe the same allocation.
    pub unsafe fn free(
        &mut self,
        address: usize,
        expected: Option<types::Expected>,
        size: Option<usize>,
    ) {
        // SAFETY: the caller supplies an owned base under the sampling lock;
        // only this explicit-free entry can bypass counts with an allowance.
        unsafe { self.free_inner(address, expected, size, true) };
    }
    /// Retire or reclaim one owned sampled allocation.
    ///
    /// # Safety
    /// Hold the sampling mutex with metadata access open. `address` must be the
    /// exact live owned base; optional expectations must describe it. A false
    /// `explicit` value is reserved for an admitted allocator operation that
    /// must not consume an unsafe allowance.
    unsafe fn free_inner(
        &mut self,
        address: usize,
        expected: Option<types::Expected>,
        size: Option<usize>,
        explicit: bool,
    ) {
        // SAFETY: The sampling mutex validates a live owned slot and its permanent type identity;
        // reference-held retirement returns before protection/purge.
        let sample = unsafe { self.lookup(address, false) };
        if explicit || expected.is_some() {
            let identity = expected.unwrap_or(types::Expected::GENERIC);
            // SAFETY: The sampling mutex validates a live owned slot and its permanent type
            // identity; reference-held retirement returns before protection/purge.
            unsafe {
                types::check(identity, sample.type_handle);
            }
        }
        if size.is_some_and(|n| n != g::SIZES[sample.class]) {
            os::fatal("sized deallocation mismatch (sampled)");
        }
        let index = (address - self.base) / (3 * os::PAGE);
        // SAFETY: the allocation lock retains this immutable original record.
        if !(unsafe { types::uncounted(sample.type_handle) }
            || (explicit && crate::interop::force_free(address)))
            && self.slots[index].references.retire()
        {
            if crate::runtime::zero_retired() && !self.slots[index].references.compiler_managed() {
                // SAFETY: this retired allocation owns an independently guarded
                // page; its usable extent is checked and remains writable until
                // the following protection. Metadata remains independently live.
                unsafe { core::ptr::write_bytes(os::ptr(sample.user), 0, sample.capacity()) };
                os::protect_required(self.page(index), os::PAGE, 0);
                os::purge(self.page(index), os::PAGE);
                self.slots[index].references.mark_cleared();
            }
            return;
        }
        // SAFETY: The sampling mutex validates a live owned slot and its permanent type identity;
        // reference-held retirement returns before protection/purge.
        unsafe { self.reclaim(sample, explicit) };
    }
    /// # Safety
    /// Hold the owning allocation lock with metadata open and final reclamation
    /// authority for this validated allocation. `permissions_checked` may be true
    /// only after this same locked operation evaluated `force_free`; registration
    /// for this allocation takes the same lock and cannot intervene.
    unsafe fn reclaim(&mut self, sample: Sample, permissions_checked: bool) {
        if !permissions_checked {
            let _allowance = crate::interop::force_free(sample.user);
        }
        let index = (sample.user - self.base) / (3 * os::PAGE);
        self.slots[index].references = References::ZERO;
        os::protect_required(self.page(index), os::PAGE, 0);
        os::purge(self.page(index), os::PAGE);
        if c::STATS {
            self.allocated -= g::SIZES[sample.class];
            self.mapped -= os::PAGE;
        }
        self.slots[index].status = 2;
        if sample.privileged {
            self.slots[index].status = 4;
            crate::runtime::retired(os::PAGE * 3);
            return;
        }
        if c::GUARDED_QUARANTINE_LENGTH == 0 {
            self.slots[index].status = 3;
            return;
        }
        let old = self.queue[self.queue_index];
        self.queue[self.queue_index] = index + 1;
        self.queue_index = (self.queue_index + 1) % c::GUARDED_QUARANTINE_LENGTH.max(1);
        if old != 0 {
            self.slots[old - 1].status = 3;
        }
    }
}
