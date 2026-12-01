//! Verify the production bitmap selectors with
//! `RUSTFLAGS=--edition=2024 kani --solver kissat tests/kani/slot_bitmap.rs`.

#[path = "../../src/slot_bitmap.rs"]
mod slot_bitmap;

mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }
}

fn in_use(used: &[u64; 4], index: usize) -> bool {
    (used[index / 64] >> (index % 64)) & 1 != 0
}

fn circular_distance(index: usize, start: usize, slots: usize) -> usize {
    if index < start {
        (slots - start) + index
    } else {
        index - start
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn first_free_returns_earliest_in_circular_order() {
    let used: [u64; 4] = kani::any();
    let slots: usize = kani::any();
    let start: usize = kani::any();
    let candidate: usize = kani::any();
    kani::assume((1..=256).contains(&slots) && start < slots && candidate < slots);

    match slot_bitmap::first_free(&used, slots, start) {
        Some(selected) => {
            assert!(selected < slots);
            assert!(!in_use(&used, selected));
            if circular_distance(candidate, start, slots)
                < circular_distance(selected, start, slots)
            {
                assert!(in_use(&used, candidate));
            }
        }
        None => {
            assert!(in_use(&used, candidate));
        }
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn free_by_rank_returns_an_in_bounds_free_slot() {
    let used: [u64; 4] = kani::any();
    let slots: usize = kani::any();
    let rank: usize = kani::any();
    kani::assume((1..=256).contains(&slots));

    if let Some(selected) = slot_bitmap::free_by_rank(&used, slots, rank) {
        assert!(selected < slots);
        assert!(!in_use(&used, selected));
    }
}

fn free_prefix_count(used: [u64; 4], end: usize) -> u32 {
    [0, 64, 128, 192]
        .into_iter()
        .zip(used)
        .map(|(start, occupied)| {
            let length = end.saturating_sub(start).min(64);
            let mask = ((1u128 << length) - 1) as u64;
            (!occupied & mask).count_ones()
        })
        .sum()
}

#[kani::proof]
#[kani::unwind(7)]
fn ranks_past_the_end_have_no_slot() {
    let used: [u64; 4] = kani::any();
    let slots = usize::from(kani::any::<u16>());
    let rank: usize = kani::any();
    kani::assume((1..=256).contains(&slots));

    let selected = slot_bitmap::free_by_rank(&used, slots, rank);
    assert_eq!(
        selected.is_none(),
        rank >= free_prefix_count(used, slots) as usize
    );
}

#[kani::proof]
#[kani::unwind(7)]
fn every_free_slot_is_selected_by_its_prefix_count() {
    let used: [u64; 4] = kani::any();
    let slots = usize::from(kani::any::<u16>());
    let slot = usize::from(kani::any::<u8>());
    kani::assume((1..=256).contains(&slots) && slot < slots && !in_use(&used, slot));
    let rank = free_prefix_count(used, slot) as usize;

    assert_eq!(slot_bitmap::free_by_rank(&used, slots, rank), Some(slot));
}
