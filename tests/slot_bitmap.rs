#![forbid(unsafe_code)]

#[path = "../src/slot_bitmap.rs"]
mod slot_bitmap;
mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}")
    }
}

fn scalar(used: &[u64; 4], slots: usize, first: usize) -> Option<usize> {
    (0..slots)
        .map(|offset| (first + offset) % slots)
        .find(|&slot| used[slot / 64] & (1 << (slot % 64)) == 0)
}

fn check(used: &[u64; 4], slots: usize) {
    let expected: Vec<_> = (0..slots)
        .filter(|&slot| used[slot / 64] & (1 << (slot % 64)) == 0)
        .collect();
    for (rank, &slot) in expected.iter().enumerate() {
        assert_eq!(slot_bitmap::free_by_rank(used, slots, rank), Some(slot));
    }
    assert_eq!(slot_bitmap::free_by_rank(used, slots, expected.len()), None);
    if slots <= 12 && !expected.is_empty() {
        // Enumerate both independent draws in the production fast-hit/fallback
        // mixture. Every eligible slot must have the same exact multiplicity.
        let mut frequency = vec![0usize; slots];
        for first in 0..slots {
            for rank in 0..expected.len() {
                let slot = if used[first / 64] & (1 << (first % 64)) == 0 {
                    first
                } else {
                    slot_bitmap::free_by_rank(used, slots, rank).unwrap()
                };
                frequency[slot] += 1;
            }
        }
        for &slot in &expected {
            assert_eq!(frequency[slot], slots);
        }
    }
    for first in 0..slots {
        assert_eq!(
            slot_bitmap::first_free(used, slots, first),
            scalar(used, slots, first),
            "slots={slots} first={first} used={used:x?}"
        );
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("zero") => {
            slot_bitmap::first_free(&[0; 4], 0, 0);
            return;
        }
        Some("oversized") => {
            slot_bitmap::first_free(&[0; 4], 257, 0);
            return;
        }
        Some("start") => {
            slot_bitmap::first_free(&[0; 4], 64, 64);
            return;
        }
        Some("rank-zero") => {
            slot_bitmap::free_by_rank(&[0; 4], 0, 0);
            return;
        }
        Some("rank-oversized") => {
            slot_bitmap::free_by_rank(&[0; 4], 257, 0);
            return;
        }
        _ => {}
    }
    // Exhaust every occupancy pattern and starting position for small slabs.
    for slots in 1..=12 {
        for occupied in 0..(1u64 << slots) {
            check(&[occupied, 0, 0, 0], slots);
        }
    }
    let mut random = 0x6a09_e667_f3bc_c909u64;
    for slots in 1..=256 {
        check(&[0; 4], slots);
        check(&[u64::MAX; 4], slots);
        // Every possible sole free slot, from every starting position. Bits
        // beyond the slab are deliberately clear to catch padding selection.
        let mut full = [0u64; 4];
        for slot in 0..slots {
            full[slot / 64] |= 1 << (slot % 64);
        }
        check(&full, slots);
        for hole in 0..slots {
            let mut used = full;
            used[hole / 64] &= !(1 << (hole % 64));
            check(&used, slots);
        }
        // Mixed occupancy includes multiple holes and word/circular crossings.
        for _ in 0..128 {
            let used = std::array::from_fn(|_| {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                random
            });
            check(&used, slots);
        }
    }
    println!(
        "circular and uniform-rank bitmap selection match scalar oracles for all slot counts 1..256"
    );
}
