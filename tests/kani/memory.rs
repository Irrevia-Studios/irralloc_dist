//! Verify bounded byte scans and link round trips with
//! `RUSTFLAGS=--edition=2024 kani --solver kissat tests/kani/memory.rs`.

#[path = "../../src/link_encoding.rs"]
mod link_encoding;
#[path = "../../src/memory.rs"]
mod memory;

#[kani::proof]
#[kani::unwind(9)]
fn zero_scan_detects_a_nonzero_byte_in_any_slice() {
    let mut bytes = [0; 64];
    let index = usize::from(kani::any::<u8>());
    let value: u8 = kani::any();
    let start = usize::from(kani::any::<u8>());
    let end = usize::from(kani::any::<u8>());
    kani::assume(index < bytes.len() && start <= end && end <= bytes.len());
    bytes[index] = value;
    let window = &bytes[start..end];

    assert_eq!(
        memory::all_zero(window),
        value == 0 || !(start..end).contains(&index)
    );
}

#[kani::proof]
#[kani::unwind(43)]
fn zero_scan_matches_a_bytewise_check_for_arbitrary_contents() {
    let bytes: [u8; 41] = kani::any();
    // Cross one 32-byte block, one word, and the single-byte tail.
    let any_nonzero = bytes.iter().fold(false, |seen, &byte| seen | (byte != 0));

    assert_eq!(memory::all_zero(&bytes), !any_nonzero);
}

#[kani::proof]
fn link_round_trip_preserves_the_original_value() {
    let storage: usize = kani::any();
    let next: usize = kani::any();
    let encoded = link_encoding::encode(storage, next);

    assert_eq!(link_encoding::decode(storage, encoded), next);
}
