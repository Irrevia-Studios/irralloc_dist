//! Verify cache identity, replacement and active/inactive transitions.

#[path = "../../src/canary_cache.rs"]
mod canary_cache;

mod config {
    pub const CANARY_CACHE: bool = true;
    pub const CANARY: usize = 8;
}

mod canary {
    pub struct Keys;

    impl Keys {
        pub const fn value(&self, _: usize, _: usize, nonce: u64, _: bool) -> u64 {
            nonce
        }
    }
}

mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }
}

use canary_cache::{Cache, SlabKey};

#[kani::proof]
#[kani::unwind(130)]
fn active_and_inactive_cache_tags_follow_their_identity() {
    let generation: u64 = kani::any();
    let active_tag: u64 = kani::any();
    let inactive_tag: u64 = kani::any();
    let slot = usize::from(kani::any::<u8>());
    let identity = SlabKey {
        base: 4096,
        type_handle: 1,
        generation,
    };
    let other_type = SlabKey {
        type_handle: 2,
        ..identity
    };
    let mut cache = Cache::EMPTY;
    cache.initialize(256);

    assert_eq!(cache.get(0, identity, slot, true), None);
    assert_eq!(
        cache.prepare(&canary::Keys, 0, identity, slot, 0, active_tag),
        Some(active_tag)
    );
    assert_eq!(cache.get(0, identity, slot, true), Some(active_tag));
    assert_eq!(cache.get(0, identity, slot, false), None);
    assert_eq!(cache.get(0, other_type, slot, true), None);

    cache.remember_inactive(0, other_type, slot, inactive_tag);
    assert_eq!(cache.get(0, identity, slot, true), Some(active_tag));
    cache.remember_inactive(0, identity, slot, inactive_tag);
    assert_eq!(cache.get(0, identity, slot, true), None);
    assert_eq!(cache.get(0, identity, slot, false), Some(inactive_tag));
}

#[kani::proof]
#[kani::unwind(130)]
fn bank_replacement_clears_the_previous_slots() {
    let tag: u64 = kani::any();
    let slot = usize::from(kani::any::<u8>());
    let different_slot = (slot + 1) % 256;
    let original = SlabKey {
        base: 4096,
        type_handle: 1,
        generation: 1,
    };
    let replacement = SlabKey {
        generation: 2,
        ..original
    };
    let mut cache = Cache::EMPTY;
    cache.initialize(256);

    cache.prepare(&canary::Keys, 0, original, slot, 0, tag);
    cache.prepare(&canary::Keys, 0, replacement, different_slot, 0, tag);

    assert_eq!(cache.get(0, original, slot, true), None);
    assert_eq!(cache.get(0, replacement, slot, true), None);
    assert_eq!(cache.get(0, replacement, different_slot, true), Some(tag));
}

#[kani::proof]
#[kani::unwind(130)]
fn changing_a_separate_bank_preserves_the_first_bank() {
    let a: u64 = kani::any();
    let b: u64 = kani::any();
    let slot = usize::from(kani::any::<u8>() & 63);
    let first = SlabKey {
        base: 4096,
        type_handle: 1,
        generation: 1,
    };
    let second = SlabKey {
        base: 8192,
        ..first
    };
    let mut cache = Cache::EMPTY;
    cache.initialize(64);
    cache.prepare(&canary::Keys, 0, first, slot, 0, a);
    cache.prepare(&canary::Keys, 1, second, slot, 0, b);
    cache.remember_inactive(1, second, slot, a);

    assert_eq!(cache.get(0, first, slot, true), Some(a));
    assert_eq!(cache.get(0, first, slot, false), None);
    assert_eq!(cache.get(0, second, slot, true), None);
    assert_eq!(cache.get(1, second, slot, true), None);
    assert_eq!(cache.get(1, second, slot, false), Some(a));
}
