#[allow(dead_code)]
#[path = "../src/canary.rs"]
mod canary;
#[path = "../src/canary_cache.rs"]
mod canary_cache;
#[allow(dead_code)]
#[path = "../src/random.rs"]
mod random;
mod config {
    pub const CANARY_CACHE: bool = true;
    pub const CANARY: usize = 8;
}
mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}")
    }
    pub fn seed(out: &mut [u8]) {
        for (i, value) in out.iter_mut().enumerate() {
            *value = (i * 7 + 19) as u8;
        }
    }
}
fn class_shape(keys: &canary::Keys, slots: usize) {
    let banks = 8192 / slots.max(64).next_power_of_two();
    let collision = 2 * banks;
    let mut cache = canary_cache::Cache::EMPTY;
    cache.initialize(slots);
    for (owner, nonce) in [(0, 1), (128, 2), (128, u64::MAX)] {
        let identity = canary_cache::SlabKey {
            base: 0x10000,
            type_handle: owner,
            generation: nonce,
        };
        // Address/type/generation differences must never hit an old tag.
        for slot in 0..slots {
            assert!(cache.get(0, identity, slot, true).is_none());
            assert!(cache.get(0, identity, slot, false).is_none());
        }
        for slot in 0..slots {
            let address = identity.base + slot * 32;
            let _ = cache.prepare(keys, 0, identity, slot, address, nonce);
            let _ = cache.prepare(keys, 0, identity, slot, address, nonce);
            let active = keys.value(address, owner, nonce, true);
            assert_eq!(cache.get(0, identity, slot, true), Some(active));
            assert_eq!(cache.get(0, identity, slot, false), None);
            let inactive = keys.value(address, owner, nonce, false);
            cache.remember_inactive(0, identity, slot, inactive);
            assert_eq!(cache.get(0, identity, slot, true), None);
            assert_eq!(cache.get(0, identity, slot, false), Some(inactive));
            assert_eq!(active & 0xff, 0);
            assert_eq!(inactive & 0xff, 0);
        }
        for different in [
            canary_cache::SlabKey {
                base: identity.base + 4096,
                ..identity
            },
            canary_cache::SlabKey {
                type_handle: owner ^ 1,
                ..identity
            },
            canary_cache::SlabKey {
                generation: nonce ^ 1,
                ..identity
            },
        ] {
            assert!(cache.get(0, different, 0, true).is_none());
            assert!(cache.get(0, different, slots - 1, false).is_none());
        }
        // A different index in the same bank replaces its validity, including
        // slots not selected in the replacement. Other banks stay independent.
        let replacement = canary_cache::SlabKey {
            base: 0x90000,
            ..identity
        };
        let _ = cache.prepare(keys, collision, replacement, 0, replacement.base, nonce);
        for slot in 0..slots {
            assert!(cache.get(0, identity, slot, true).is_none());
            assert!(cache.get(0, identity, slot, false).is_none());
            assert_eq!(
                cache.get(collision, replacement, slot, true).is_some(),
                slot == 0
            );
        }
        // Retiring an evicted slot does not evict the current bank owner.
        cache.remember_inactive(
            0,
            identity,
            0,
            keys.value(identity.base, owner, nonce, false),
        );
        let _ = cache.prepare(
            keys,
            1,
            identity,
            slots - 1,
            identity.base + (slots - 1) * 32,
            nonce,
        );
        assert!(cache.get(collision, replacement, 0, true).is_some());
        assert!(cache.get(1, identity, slots - 1, true).is_some());
    }
    // Alternating permanent guards must still allow every usable bank.
    cache = canary_cache::Cache::EMPTY;
    cache.initialize(slots);
    for n in 0..banks {
        let identity = canary_cache::SlabKey {
            base: 0x100000 + n * 8192,
            type_handle: n,
            generation: 7,
        };
        let _ = cache.prepare(keys, n * 2, identity, 0, identity.base, 7);
    }
    for n in 0..banks {
        let identity = canary_cache::SlabKey {
            base: 0x100000 + n * 8192,
            type_handle: n,
            generation: 7,
        };
        assert_eq!(
            cache.get(n * 2, identity, 0, true),
            Some(keys.value(identity.base, n, 7, true))
        );
    }
    // Reuse invalidates the old inactive state without changing another live
    // slot. Reinitialization also invalidates every prior cached value.
    let identity = canary_cache::SlabKey {
        base: 0x10000,
        type_handle: 9,
        generation: 3,
    };
    let _ = cache.prepare(keys, 0, identity, 1, identity.base + 32, 1);
    for nonce in 2..32 {
        let active = cache.prepare(keys, 0, identity, 0, identity.base, nonce);
        assert_eq!(active, Some(keys.value(identity.base, 9, nonce, true)));
        assert_eq!(cache.get(0, identity, 0, true), active);
        assert_eq!(cache.get(0, identity, 0, false), None);
        cache.remember_inactive(0, identity, 0, keys.value(identity.base, 9, nonce, false));
        assert_eq!(cache.get(0, identity, 0, true), None);
        assert_eq!(
            cache.get(0, identity, 0, false),
            Some(keys.value(identity.base, 9, nonce, false))
        );
        assert_eq!(
            cache.get(0, identity, 1, true),
            Some(keys.value(identity.base + 32, 9, 1, true))
        );
        assert_eq!(cache.get(0, identity, 1, false), None);
    }
    cache.initialize(slots);
    assert_eq!(cache.get(0, identity, 0, false), None);
    assert_eq!(cache.get(0, identity, 1, true), None);
}
fn main() {
    let mut random = random::Random::empty();
    random.initialize();
    let keys = canary::Keys::new(&mut random);
    for slots in [36, 51, 64, 85, 128, 256] {
        class_shape(&keys, slots);
    }
    assert_eq!(core::mem::size_of::<canary_cache::Cache>(), 70664);
}
