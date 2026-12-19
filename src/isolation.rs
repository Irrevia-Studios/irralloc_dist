//! Opt-in, permanent type domains. Class reservations are created on demand.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Class/domain indices are checked and checked mapping-size arithmetic precedes publication; permanent entries stay within their budgeted reservations."
)]
use crate::{
    config as c, geometry as g,
    lock::Mutex,
    os,
    random::Random,
    slab::{self, Class},
    state::State,
    types,
};
use core::{mem, sync::atomic::Ordering};

struct Domain {
    classes: [usize; g::CLASSES],
}
struct Entry {
    start: usize,
    class: Mutex<Class>,
}
pub struct Domains {
    entries: [usize; c::ISOLATED_TYPES_MAX],
    count: usize,
    reserved: usize,
    pub rng: Random,
}

impl Domains {
    fn budget(&self, extra: usize) -> bool {
        self.reserved
            .checked_add(extra)
            .is_some_and(|n| n <= c::ISOLATED_VA_BUDGET)
    }
    /// Permanently select an isolated domain for an interned type record.
    ///
    /// # Safety
    /// Hold this domain registry's mutex with metadata access open. `handle`
    /// must identify a permanent known record whose allocation route has not
    /// yet been selected.
    pub unsafe fn register(&mut self, handle: usize) -> bool {
        // SAFETY: The interned handle identifies a permanent validated Record; metadata access is
        // open and its domain field is atomic.
        let selection = unsafe { types::domain(handle) };
        let selected = selection.load(Ordering::Acquire);
        if selected > 1 {
            return true;
        }
        if selected == 1 {
            os::set_errno(os::EBUSY);
            return false;
        }
        let bytes = os::page(mem::size_of::<Domain>())
            .unwrap_or_else(|| os::fatal("invalid domain geometry"));
        let total = bytes + 2 * os::PAGE;
        if self.count == c::ISOLATED_TYPES_MAX || !self.budget(total) {
            os::set_errno(os::ENOMEM);
            return false;
        }
        let Some(domain) = os::guarded(bytes, os::PAGE, false, &mut self.rng) else {
            return false;
        };
        if !os::metadata_rw(domain, bytes) {
            os::unmap(domain - os::PAGE, total);
            return false;
        }
        if selection
            .compare_exchange(0, domain, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            os::unmap(domain - os::PAGE, total);
            os::set_errno(os::EBUSY);
            return false;
        }
        self.entries[self.count] = domain;
        self.count += 1;
        self.reserved += total;
        true
    }
    /// Obtain or initialize one class in a registered isolated domain.
    ///
    /// # Safety
    /// Hold this domain registry's mutex with metadata access open. `domain`
    /// must be the permanent selection returned for an interned record in this
    /// registry, `s` must be the live process state, and `index` must identify
    /// the allocation's compiled size class.
    pub unsafe fn class(
        &mut self,
        s: &State,
        domain: usize,
        index: usize,
    ) -> Option<&'static Mutex<Class>> {
        if index >= g::CLASSES || !self.entries[..self.count].contains(&domain) {
            os::fatal("invalid isolated domain");
        }
        // SAFETY: The domain mutex excludes entry mutation. Registry membership and class index
        // are checked; existing entries are permanent, while new page-aligned mappings
        // are committed and exclusively initialized before publication.
        let d = unsafe { &mut *os::pointer::<Domain>(domain) };
        if d.classes[index] != 0 {
            // SAFETY: The domain mutex excludes entry mutation. Registry membership and class
            // index are checked; existing entries are permanent, while new page-aligned
            // mappings are committed and exclusively initialized before publication.
            return Some(unsafe { &(*os::pointer::<Entry>(d.classes[index])).class });
        }
        let size = os::page(mem::size_of::<Entry>())?;
        let meta = slab::metadata_bytes(c::ISOLATED_REGION_SIZE, index);
        let metadata = size.checked_add(meta)?;
        let user_bytes = c::ISOLATED_REGION_SIZE.checked_add(2 * os::PAGE)?;
        let meta_bytes = metadata.checked_add(2 * os::PAGE)?;
        let total = user_bytes.checked_add(meta_bytes)?;
        if !self.budget(total) {
            os::set_errno(os::ENOMEM);
            os::allocation_failure(2);
            return None;
        }
        let entry = os::guarded(metadata, os::PAGE, false, &mut self.rng)?;
        if !os::metadata_rw(entry, size) {
            os::unmap(entry - os::PAGE, meta_bytes);
            return None;
        }
        let Some(start) = os::guarded(c::ISOLATED_REGION_SIZE, os::PAGE, false, &mut self.rng)
        else {
            os::unmap(entry - os::PAGE, meta_bytes);
            return None;
        };
        // SAFETY: The domain mutex excludes entry mutation. Registry membership and class index
        // are checked; existing entries are permanent, while new page-aligned mappings
        // are committed and exclusively initialized before publication.
        let class = unsafe { &(*os::pointer::<Entry>(entry)).class };
        // SAFETY: The domain mutex excludes entry mutation. Registry membership and class index
        // are checked; existing entries are permanent, while new page-aligned mappings
        // are committed and exclusively initialized before publication.
        unsafe {
            core::ptr::addr_of_mut!((*os::pointer::<Entry>(entry)).start).write(start);
        }
        // SAFETY: The domain mutex excludes entry mutation. Registry membership and class index
        // are checked; existing entries are permanent, while new page-aligned mappings
        // are committed and exclusively initialized before publication.
        unsafe {
            (&mut *class.raw()).initialize(
                index,
                g::ARENAS,
                start,
                entry + size,
                c::ISOLATED_REGION_SIZE,
                &mut self.rng,
            );
        }
        d.classes[index] = entry;
        s.isolated_low
            .try_update(Ordering::Release, Ordering::Relaxed, |old| {
                Some(if old == 0 { start } else { old.min(start) })
            })
            .unwrap_or_else(|_| os::fatal("invalid isolation publication"));
        // Publishing high after low lets an Acquire reader of a new high also
        // observe its low. These mappings remain reserved for process lifetime.
        s.isolated_high
            .fetch_max(start + c::ISOLATED_REGION_SIZE, Ordering::Release);
        self.reserved += total;
        os::label(start, c::ISOLATED_REGION_SIZE, b"irralloc isolated\0");
        Some(class)
    }
    /// Find the permanent class reservation containing a numeric address.
    ///
    /// # Safety
    /// Hold this domain registry's mutex with metadata access open. Every
    /// published domain and entry must remain initialized and permanently
    /// mapped for the traversal.
    pub unsafe fn owner(&self, address: usize) -> Option<&'static Mutex<Class>> {
        for &domain in &self.entries[..self.count] {
            // SAFETY: The held domain mutex protects this permanent registry and its initialized
            // Entry mappings; only registered nonzero addresses are dereferenced.
            let d = unsafe { &*os::pointer::<Domain>(domain) };
            for &entry in &d.classes {
                if entry == 0 {
                    continue;
                }
                // SAFETY: The held domain mutex protects this permanent registry and its
                // initialized Entry mappings; only registered nonzero addresses are
                // dereferenced.
                let class = unsafe { &(*os::pointer::<Entry>(entry)).class };
                // SAFETY: The held domain mutex protects this permanent registry and its
                // initialized Entry mappings; only registered nonzero addresses are
                // dereferenced.
                let start = unsafe { (*os::pointer::<Entry>(entry)).start };
                if address >= start && address < start + c::ISOLATED_REGION_SIZE {
                    return Some(class);
                }
            }
        }
        None
    }
    /// Visit every class published in the permanent domain registry.
    ///
    /// # Safety
    /// Hold this domain registry's mutex with metadata access open. Published
    /// domain and entry mappings must remain initialized; the callback must not
    /// mutate the registry or use a class value without acquiring its mutex.
    pub unsafe fn visit(&self, mut f: impl FnMut(&Mutex<Class>)) {
        for &domain in &self.entries[..self.count] {
            // SAFETY: The held domain mutex protects the permanent initialized registry. Nonzero
            // entry addresses refer to live Mutex<Class> objects, whose values require
            // their own locks.
            for &entry in unsafe { &(*os::pointer::<Domain>(domain)).classes } {
                if entry != 0 {
                    // SAFETY: The held domain mutex protects the permanent initialized registry.
                    // Nonzero entry addresses refer to live Mutex<Class> objects, whose
                    // values require their own locks.
                    f(unsafe { &(*os::pointer::<Entry>(entry)).class });
                }
            }
        }
    }
}
pub fn owner(s: &State, address: usize) -> Option<&'static Mutex<Class>> {
    let high = s.isolated_high.load(Ordering::Acquire);
    if address >= high || address < s.isolated_low.load(Ordering::Acquire) {
        return None;
    }
    // SAFETY: Metadata access is open and the domain mutex stabilizes the permanent registry;
    // owner validates entry ranges before deriving a class reference.
    unsafe { s.domains.lock().owner(address) }
}
