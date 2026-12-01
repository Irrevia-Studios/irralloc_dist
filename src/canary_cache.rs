//! Bounded direct-mapped tags for hot shared small-allocation classes.
#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Validated class geometry bounds shifts, banks, slots and bitmap ranges within the fixed cache."
)]
use crate::{canary::Keys, config as c, os};

const ENABLED: bool = c::CANARY_CACHE && c::CANARY != 0;
const ENTRIES: usize = 8192;
const TAGS: usize = if ENABLED { ENTRIES } else { 0 };
const BANKS: usize = if ENABLED { 128 } else { 0 };
const GEOMETRIES: usize = if ENABLED { 1 } else { 0 };

#[derive(Clone, Copy)]
struct Geometry {
    slots: usize,
}
const fn slot_shift(slots: usize) -> usize {
    if slots <= 64 {
        6
    } else if slots <= 128 {
        7
    } else {
        8
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SlabKey {
    pub base: usize,
    pub type_handle: usize,
    pub generation: u64,
}
// Full identity comparisons precede every hit. Collisions and generation
// changes cause misses, never tag reuse across different slabs or types.
// Primitive arrays retain valid zero-filled mmap representations. No per-slab
// storage, additional mapping, allocation, lock or raw access is introduced.
#[repr(C)]
pub struct Cache {
    tags: [u64; TAGS],
    valid: [u64; TAGS / 64],
    active: [u64; TAGS / 64],
    identities: [SlabKey; BANKS],
    geometry: [Geometry; GEOMETRIES],
}
const _: () = assert!(
    core::mem::size_of::<Cache>() == if ENABLED { 70664 } else { 0 },
    "invalid bounded canary cache representation"
);
impl Default for Cache {
    fn default() -> Self {
        Self::EMPTY
    }
}
impl Cache {
    #[allow(
        clippy::large_stack_arrays,
        reason = "Production state is zero-filled mmap metadata; host fixtures instantiate this bounded cache without recursive allocator allocation."
    )]
    pub const EMPTY: Self = Self {
        tags: [0; TAGS],
        valid: [0; TAGS / 64],
        active: [0; TAGS / 64],
        identities: [SlabKey {
            base: 0,
            type_handle: 0,
            generation: 0,
        }; BANKS],
        geometry: [Geometry { slots: 0 }; GEOMETRIES],
    };
    pub fn initialize(&mut self, slots: usize) {
        if !ENABLED {
            return;
        }
        if slots == 0 || slots > 256 {
            os::fatal("invalid canary cache geometry");
        }
        let geometry = self
            .geometry
            .first_mut()
            .unwrap_or_else(|| os::fatal("missing canary cache geometry"));
        *geometry = Geometry { slots };
        self.valid.fill(0);
    }
    fn coordinates(&self, slab: usize, slot: usize) -> (usize, usize) {
        let geometry = self
            .geometry
            .first()
            .unwrap_or_else(|| os::fatal("missing canary cache geometry"));
        if geometry.slots == 0 || geometry.slots > 256 || slot >= geometry.slots {
            os::fatal("invalid canary cache slot geometry");
        }
        // Default alternating guard slabs make usable indices even. Fold an
        // adjacent bit so that stride does not leave half the banks unused.
        let shift = slot_shift(geometry.slots);
        let bank = (slab ^ (slab >> 1)) & ((ENTRIES >> shift) - 1);
        (bank, (bank << shift) + slot)
    }
    pub fn get(&self, slab: usize, identity: SlabKey, slot: usize, active: bool) -> Option<u64> {
        if !ENABLED {
            return None;
        }
        let (bank, index) = self.coordinates(slab, slot);
        let bit = 1u64 << (index % 64);
        if self.identities[bank] != identity
            || self.valid[index / 64] & bit == 0
            || (self.active[index / 64] & bit != 0) != active
        {
            return None;
        }
        Some(self.tags[index])
    }
    pub fn prepare(
        &mut self,
        keys: &Keys,
        slab: usize,
        identity: SlabKey,
        slot: usize,
        address: usize,
        allocation_nonce: u64,
    ) -> Option<u64> {
        if !ENABLED {
            return None;
        }
        let (bank, index) = self.coordinates(slab, slot);
        if self.identities[bank] != identity {
            // Invalidate only this bank's 8/16/32-byte validity span. Stale
            // tags and state bits cannot satisfy a hit through cleared bits.
            let slots = self
                .geometry
                .first()
                .unwrap_or_else(|| os::fatal("missing canary cache geometry"))
                .slots;
            let shift = slot_shift(slots);
            let first = (bank << shift) / 64;
            let words = 1usize << (shift - 6);
            self.valid[first..first + words].fill(0);
            self.identities[bank] = identity;
        }
        let tag = keys.value(address, identity.type_handle, allocation_nonce, true);
        self.tags[index] = tag;
        let bit = 1u64 << (index % 64);
        self.valid[index / 64] |= bit;
        self.active[index / 64] |= bit;
        Some(tag)
    }
    /// Remember the current allocation's already derived inactive value.
    /// A release never evicts a different bank owner merely to retain a tag.
    pub fn remember_inactive(&mut self, slab: usize, identity: SlabKey, slot: usize, tag: u64) {
        if !ENABLED {
            return;
        }
        let (bank, index) = self.coordinates(slab, slot);
        if self.identities[bank] == identity {
            let bit = 1u64 << (index % 64);
            self.tags[index] = tag;
            self.valid[index / 64] |= bit;
            self.active[index / 64] &= !bit;
        }
    }
}
