//! Counted allocation-wide allowances for deliberately uninstrumented calls.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Hash indices are masked; pool extents and every intrusive traversal are checked before raw access."
)]
use crate::{os, state::State, types};
use core::sync::atomic::{AtomicUsize, Ordering};
const BUCKETS: usize = 1024;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(
    clippy::exhaustive_structs,
    unnameable_types,
    reason = "The C ABI names this opaque allocation identity and serial pair through include/irralloc.h."
)]
pub struct Token {
    pub allocation: usize,
    pub serial: usize,
}
impl Token {
    pub const NONE: Self = Self {
        allocation: 0,
        serial: 0,
    };
}
const _: () = assert!(
    core::mem::size_of::<Token>() == 16 && core::mem::align_of::<Token>() == 8,
    "invalid unsafe token ABI"
);
#[derive(Clone, Copy)]
struct Node {
    token: Token,
    length: usize,
    freed: bool,
    mapped: bool,
    permanent: bool,
    next_serial: usize,
    next_base: usize,
}
pub struct Registry {
    serials: [usize; BUCKETS],
    bases: [usize; BUCKETS],
    serial: usize,
    free: usize,
}
const _: () = assert!(
    core::mem::align_of::<Node>() <= 8,
    "allowance node alignment exceeds pool alignment"
);
const fn bucket(value: usize) -> usize {
    // Avalanche high address/serial bits before masking. Multiplication followed
    // only by rotation left systematic collisions every 8 GiB.
    let mut mixed = value ^ (value >> 30);
    mixed = mixed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed ^= mixed >> 27;
    mixed = mixed.wrapping_mul(0x94d0_49bb_1331_11eb);
    (mixed ^ (mixed >> 31)) & (BUCKETS - 1)
}
fn pointer(address: usize) -> *mut Node {
    types::metadata_range(address, core::mem::size_of::<Node>());
    os::pointer(address)
}
fn step(remaining: &mut usize) {
    if *remaining == 0 {
        os::fatal("cyclic unsafe allowance registry");
    }
    *remaining -= 1;
}
impl Registry {
    /// # Safety
    /// Hold this registry's mutex with metadata access open. Live allocations
    /// require their owning allocation lock first; a previously retired
    /// identity may instead use an existing mapped registry record. `base`,
    /// `length` and flags must match that validated generation/record, rather
    /// than a replacement allocation. No detached node may remain in an active
    /// chain.
    pub unsafe fn allow(
        &mut self,
        s: &State,
        base: usize,
        length: usize,
        freed: bool,
        permanent: bool,
    ) -> Option<Token> {
        let next = self
            .serial
            .checked_add(1)
            .unwrap_or_else(|| os::fatal("unsafe allowance serial overflow"));
        let address = if self.free == 0 {
            s.types.lock().allocate(core::mem::size_of::<Node>())?
        } else {
            let at = self.free;
            // SAFETY: this detached, pool-bounded node is owned by the registry
            // free list and no token or base chain retains it.
            let encoded = unsafe { (*pointer(at)).next_serial };
            let storage = at + core::mem::offset_of!(Node, next_serial);
            let next = crate::link_encoding::decode(storage, encoded);
            if next != 0 {
                let _checked = pointer(next);
                if next == at {
                    os::fatal("cyclic unsafe allowance free list");
                }
            }
            self.free = next;
            at
        };
        self.serial = next;
        let token = Token {
            allocation: base,
            serial: next,
        };
        let key = bucket(next);
        let owner = bucket(base);
        // SAFETY: a fresh or exclusively detached aligned Node has a committed
        // pool extent. Both hash chains publish only after complete initialization.
        unsafe {
            pointer(address).write(Node {
                token,
                length,
                freed,
                mapped: true,
                permanent,
                next_serial: self.serials[key],
                next_base: self.bases[owner],
            });
        };
        self.serials[key] = address;
        self.bases[owner] = address;
        ACTIVE.fetch_add(1, Ordering::AcqRel);
        Some(token)
    }
    /// Register a nested allowance for retained retired storage, if present.
    ///
    /// # Safety
    /// Hold this registry's mutex with metadata access open. If `address`
    /// belongs to a currently live allocation, its owning allocation lock must
    /// precede the registry lock; callers may use this fallback only after that
    /// locked lookup found no live generation. Existing registry nodes must be
    /// initialized and remain linked for the complete traversal.
    pub unsafe fn allow_retired(&mut self, s: &State, address: usize) -> Option<Token> {
        let mut remaining = types::POOL_BYTES / core::mem::size_of::<Node>();
        for &head in &self.bases {
            let mut at = head;
            while at != 0 {
                step(&mut remaining);
                // SAFETY: the registry lock stabilizes each fully initialized,
                // pool-bounded node; only copied fields survive a new registration.
                let node = unsafe { pointer(at).read() };
                if (node.freed || node.permanent)
                    && node.mapped
                    && address >= node.token.allocation
                    && address - node.token.allocation < node.length.max(1)
                {
                    // SAFETY: the existing registration retains this allocation's
                    // identity. A new token cannot authorize a replacement object.
                    return unsafe {
                        self.allow(s, node.token.allocation, node.length, true, node.permanent)
                    };
                }
                at = node.next_base;
            }
        }
        Some(Token::NONE)
    }
    /// Mark every active allowance for one allocation generation as retired.
    ///
    /// # Safety
    /// Hold the allocation's owning lock before this registry's mutex, with
    /// metadata access open. `base` must identify the generation being retired;
    /// a replacement allocation at the same address must not yet be published.
    pub unsafe fn force_free(&mut self, base: usize) -> bool {
        let mut at = self.bases[bucket(base)];
        let mut remaining = types::POOL_BYTES / core::mem::size_of::<Node>();
        let mut allowed = false;
        while at != 0 {
            step(&mut remaining);
            // SAFETY: the registry lock owns this pool-bounded node; marking it
            // freed retains its token and chains until the matching revoke.
            let node = unsafe { &mut *pointer(at) };
            if node.token.allocation == base && !node.freed {
                allowed |= node.token.serial != 0;
                node.freed = true;
            }
            at = node.next_base;
        }
        allowed
    }
    /// Update registrations after an in-place change of retained usable bounds.
    ///
    /// # Safety
    /// Hold the allocation lock before the registry lock, with metadata access
    /// open. `base` must name the stabilized allocation generation and `length`
    /// its retained logical extent. Permanent addresses must never be reused.
    pub unsafe fn update_extent(&mut self, base: usize, length: usize) {
        let mut at = self.bases[bucket(base)];
        let mut remaining = types::POOL_BYTES / core::mem::size_of::<Node>();
        while at != 0 {
            step(&mut remaining);
            // SAFETY: the allocation and registry locks stabilize the live
            // generation and this pool-bounded node. Copy its link before the
            // next access; no node is detached by an extent update.
            let node = unsafe { &mut *pointer(at) };
            if node.token.allocation == base && node.mapped && (!node.freed || node.permanent) {
                // Ordinary freed generations may share a reused base: leave
                // them untouched. Permanent addresses have one generation,
                // including their retained inactive identity after revocation.
                node.length = length;
            }
            at = node.next_base;
        }
    }
    /// Stop retired-allowance lookup for a mapping that is about to disappear.
    ///
    /// # Safety
    /// Hold the mapping's owning allocation lock before this registry's mutex,
    /// with metadata access open. `[base, base + length)` must be the validated
    /// mapping being permanently unmapped, and the range addition must not
    /// overflow.
    pub unsafe fn forget_range(&mut self, base: usize, length: usize) {
        let mut remaining = types::POOL_BYTES / core::mem::size_of::<Node>();
        for &head in &self.bases {
            let mut at = head;
            while at != 0 {
                step(&mut remaining);
                // SAFETY: registry-locked nodes remain initialized and pool-bounded;
                // clearing tracking cannot publish or authorize a replacement object.
                let node = unsafe { &mut *pointer(at) };
                if node.token.allocation >= base && node.token.allocation - base < length {
                    node.mapped = false;
                }
                at = node.next_base;
            }
        }
    }
    /// Check whether a permanent allocation retains its inactive identity.
    ///
    /// # Safety
    /// Hold this registry's mutex with metadata access open. Every nonzero base
    /// chain link must identify a fully initialized pool-bounded node.
    unsafe fn permanent_tracked(&self, base: usize) -> bool {
        let mut at = self.bases[bucket(base)];
        let mut remaining = types::POOL_BYTES / core::mem::size_of::<Node>();
        while at != 0 {
            step(&mut remaining);
            // SAFETY: caller holds the registry lock; only initialized bounded
            // nodes enter this chain and no borrow survives its traversal.
            let node = unsafe { pointer(at).read() };
            if node.token.allocation == base && node.permanent && node.token.serial == 0 {
                return true;
            }
            at = node.next_base;
        }
        false
    }
    /// # Safety
    /// Hold the registry mutex with metadata open. `at` must be a checked live
    /// Node just detached from its serial chain, and `node` its current copied
    /// contents. Its base chain must still contain it exactly once.
    unsafe fn release_node(&mut self, at: usize, node: Node) {
        // Retain exactly one inactive identity for an allocation whose virtual
        // address is permanently reserved, including after its region table entry
        // disappears. This keeps duplicate revokes fatal without retaining every
        // token or adding work to frees when no active allowances exist.
        // SAFETY: caller holds the registry lock over initialized bounded chains.
        if node.permanent && !unsafe { self.permanent_tracked(node.token.allocation) } {
            // SAFETY: the serial chain detached this node; the base chain keeps
            // its initialized identity, extent and permanent mapping evidence.
            unsafe { (*pointer(at)).token.serial = 0 };
            return;
        }
        let owner = bucket(node.token.allocation);
        let mut link = self.bases[owner];
        let mut prior = 0;
        let mut remaining = types::POOL_BYTES / core::mem::size_of::<Node>();
        while link != at {
            if link == 0 {
                os::fatal("missing unsafe allowance base link");
            }
            step(&mut remaining);
            prior = link;
            // SAFETY: this checked, initialized base-chain node remains live.
            link = unsafe { (*pointer(link)).next_base };
        }
        if prior == 0 {
            self.bases[owner] = node.next_base;
        } else {
            // SAFETY: prior is distinct and checked; no borrow survives unlink.
            unsafe { (*pointer(prior)).next_base = node.next_base };
        }
        let storage = at + core::mem::offset_of!(Node, next_serial);
        // SAFETY: both chains detached this pool-bounded aligned node. Its
        // intrusive free link is initialized before exclusive reuse; serials
        // never repeat. The field offset stays within the checked Node extent.
        unsafe { (*pointer(at)).next_serial = crate::link_encoding::encode(storage, self.free) };
        self.free = at;
    }
    /// Revoke one previously issued allowance token.
    ///
    /// # Safety
    /// Hold this registry's mutex with metadata access open. `token` must be
    /// either `Token::NONE` or an exact token issued by this registry. `managed`
    /// must accurately state whether the token's base currently belongs to any
    /// allocator-managed generation; it controls whether a missing serial is a
    /// fatal ownership error.
    pub unsafe fn revoke(&mut self, token: Token, managed: bool) {
        if token.serial == 0 && token.allocation == 0 {
            return;
        }
        let key = bucket(token.serial);
        let mut at = self.serials[key];
        let mut previous = 0;
        let mut remaining = types::POOL_BYTES / core::mem::size_of::<Node>();
        while at != 0 {
            step(&mut remaining);
            // SAFETY: the registry lock holds a checked initialized chain node;
            // copy links before mutation so no mutable metadata references alias.
            let node = unsafe { pointer(at).read() };
            if node.token.serial != token.serial {
                previous = at;
                at = node.next_serial;
                continue;
            }
            if node.token.allocation != token.allocation {
                os::fatal("invalid unsafe allowance token");
            }
            if previous == 0 {
                self.serials[key] = node.next_serial;
            } else {
                // SAFETY: previous is a distinct checked node in this locked chain.
                unsafe { (*pointer(previous)).next_serial = node.next_serial };
            }
            // SAFETY: this locked, bounded node has left the serial chain; the
            // helper either retains one permanent identity or recycles the node.
            unsafe { self.release_node(at, node) };
            if ACTIVE.fetch_sub(1, Ordering::AcqRel) == 0 {
                os::fatal("unsafe allowance count underflow");
            }
            return;
        }
        // SAFETY: caller owns the registry lock and all nodes remain initialized.
        if managed || unsafe { self.permanent_tracked(token.allocation) } {
            os::fatal("unsafe allowance revoke underflow");
        }
    }
}
pub fn enabled() -> bool {
    ACTIVE.load(Ordering::Acquire) != 0
}
pub fn reset_bootstrap() {
    // Only the initializer-recovery child discards unpublished registry storage.
    // No token published to another thread can survive that abandoned state.
    ACTIVE.store(0, Ordering::Release);
}
pub fn force_free(base: usize) -> bool {
    if !enabled() {
        return false;
    }
    // SAFETY: called with metadata access and the owning allocation lock; the
    // registry lock is later in fork order and only copied identities are retained.
    unsafe { crate::state::get().interop.lock().force_free(base) }
}
pub fn update_extent(base: usize, length: usize, permanent: bool) {
    // Ordinary inactive records recycle. A permanent mapping can retain an
    // inactive identity even when no active token remains anywhere.
    if !enabled() && !permanent {
        return;
    }
    // SAFETY: the caller holds the live allocation's lock with metadata access
    // open. Taking the registry lock follows the established owner/registry order.
    unsafe {
        crate::state::get()
            .interop
            .lock()
            .update_extent(base, length);
    };
}
pub fn forget_range(base: usize, length: usize) {
    if !enabled() {
        return;
    }
    // SAFETY: the caller owns this mapping under its region lock; metadata
    // access is open and registry mutation follows allocation-lock fork order.
    unsafe {
        crate::state::get()
            .interop
            .lock()
            .forget_range(base, length);
    };
}
