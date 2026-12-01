//! Bounded byte checks, including tails too short for a word load.
#![forbid(unsafe_code)]
#![allow(
    clippy::host_endian_bytes,
    reason = "Zero comparison is independent of byte order."
)]
pub fn all_zero(bytes: &[u8]) -> bool {
    let (blocks, tail) = bytes.as_chunks::<32>();
    let blocks_zero = blocks.iter().all(|block| {
        block
            .as_chunks::<8>()
            .0
            .iter()
            .fold(0u64, |seen, &word| seen | u64::from_ne_bytes(word))
            == 0
    });
    let (words, tail) = tail.as_chunks::<8>();
    blocks_zero
        && words.iter().all(|&word| u64::from_ne_bytes(word) == 0)
        && tail.iter().all(|&byte| byte == 0)
}
