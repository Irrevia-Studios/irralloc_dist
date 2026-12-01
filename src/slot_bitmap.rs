//! Circular and uniform-rank selection over the slab's bounded occupancy bitmap.
#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Validated geometry bounds the bitmap to four words; shifts are in 0..64 and returned slot indices are below slots."
)]

/// Return the unused slot at zero-based `rank` in increasing slot order.
pub fn free_by_rank(used: &[u64; 4], slots: usize, mut rank: usize) -> Option<usize> {
    if slots == 0 || slots > 256 {
        crate::os::fatal("invalid slab bitmap geometry");
    }
    let last = (slots - 1) / 64;
    for (word, &occupied) in used[..=last].iter().enumerate() {
        let mut free = !occupied;
        if word == last {
            free &= u64::MAX >> (63 - (slots - 1) % 64);
        }
        let count = usize::try_from(free.count_ones())
            .unwrap_or_else(|_| crate::os::fatal("invalid bitmap population width"));
        if rank >= count {
            rank -= count;
            continue;
        }
        let mut base = word * 64;
        if free == u64::MAX {
            return Some(base + rank);
        }
        // Select a set bit in at most six bounded population-count steps.
        // A zero rank needs only the lowest set bit of the remaining word.
        for shift in [32, 16, 8, 4, 2, 1] {
            if rank == 0 {
                break;
            }
            let lower = free & ((1u64 << shift) - 1);
            let count = usize::try_from(lower.count_ones())
                .unwrap_or_else(|_| crate::os::fatal("invalid bitmap population width"));
            if rank >= count {
                rank -= count;
                free >>= shift;
                base += shift;
            } else {
                free = lower;
            }
        }
        return Some(
            base + usize::try_from(free.trailing_zeros())
                .unwrap_or_else(|_| crate::os::fatal("invalid bitmap bit width")),
        );
    }
    None
}

/// Return the first unused slot in circular order beginning at `first`.
pub fn first_free(used: &[u64; 4], slots: usize, first: usize) -> Option<usize> {
    if slots == 0 || slots > 256 || first >= slots {
        crate::os::fatal("invalid slab bitmap geometry");
    }
    let start = first / 64;
    let last = (slots - 1) / 64;
    let suffix = u64::MAX << (first % 64);
    let valid_last = u64::MAX >> (63 - (slots - 1) % 64);

    // Search [first, slots), masking unused bits in the final word even when
    // metadata leaves those bits clear. No padding bit may name a slot.
    let mut word = start;
    let mut free = !used[word] & suffix;
    loop {
        if word == last {
            free &= valid_last;
        }
        if free != 0 {
            return Some(
                word * 64
                    + usize::try_from(free.trailing_zeros())
                        .unwrap_or_else(|_| crate::os::fatal("invalid bitmap bit width")),
            );
        }
        if word == last {
            break;
        }
        word += 1;
        free = !used[word];
    }

    // Wrap once through [0, first). Whole words precede the starting word;
    // its prefix is disjoint from the suffix already examined above.
    for (word, &occupied) in used[..start].iter().enumerate() {
        let free = !occupied;
        if free != 0 {
            return Some(
                word * 64
                    + usize::try_from(free.trailing_zeros())
                        .unwrap_or_else(|_| crate::os::fatal("invalid bitmap bit width")),
            );
        }
    }
    let free = !used[start] & !suffix;
    if free == 0 {
        None
    } else {
        Some(
            start * 64
                + usize::try_from(free.trailing_zeros())
                    .unwrap_or_else(|_| crate::os::fatal("invalid bitmap bit width")),
        )
    }
}
