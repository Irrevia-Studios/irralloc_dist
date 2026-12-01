//! Cached, uniformly sampled `ChaCha8` output with bounded reseeding.
#![allow(
    clippy::host_endian_bytes,
    clippy::little_endian_bytes,
    reason = "Native uniform words have no wire representation; little-endian stream derivation matches ChaCha."
)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Cache offsets are bounded by slice lengths; 128-bit sampling products and block counters fit their proved widths, while wraparound is explicit."
)]
#![forbid(unsafe_code)]
use crate::os;
use chacha20::{
    ChaCha8Rng,
    rand_core::{Rng as _, SeedableRng as _},
};
use zeroize::Zeroize as _;

const CACHE_SIZE: usize = 1024;
const RESEED_BYTES: usize = 256 * 1024;
const _: () = assert!(
    CACHE_SIZE.is_multiple_of(64) && RESEED_BYTES.is_multiple_of(CACHE_SIZE),
    "RNG cache must contain whole ChaCha blocks and divide the reseed interval"
);

// Construct the upstream object on the stack. mmap-backed allocator state
// stores only primitive arrays/integers, never an assumed upstream layout.
// The zeroize feature clears the upstream core and buffer when it is dropped.
pub fn keystream(key: &[u8; 32], stream: u64, block: u64, output: &mut [u8]) {
    let mut rng = ChaCha8Rng::from_seed(*key);
    rng.set_stream(stream);
    rng.set_word_pos(u128::from(block) * 16);
    rng.fill_bytes(output);
}
pub struct Random {
    key: [u8; 32],
    stream: u64,
    cache: [u8; CACHE_SIZE],
    index: usize,
    generated: usize,
    initialized: bool,
}
impl Drop for Random {
    fn drop(&mut self) {
        // Permanent mmap-backed state is never dropped. This erases temporary
        // parent RNGs on the stack after they have derived the allocator streams.
        self.key.zeroize();
        self.stream.zeroize();
        self.cache.zeroize();
    }
}
impl Random {
    pub const fn empty() -> Self {
        Self {
            key: [0; 32],
            stream: 0,
            cache: [0; CACHE_SIZE],
            index: CACHE_SIZE,
            generated: 0,
            initialized: false,
        }
    }
    pub fn initialize(&mut self) {
        let mut material = [0u8; 40];
        os::seed(&mut material);
        self.initialize_material(&mut material);
    }
    fn initialize_material(&mut self, material: &mut [u8; 40]) {
        self.key.zeroize();
        self.key.copy_from_slice(&material[..32]);
        self.stream = u64::from_le_bytes(
            material[32..]
                .try_into()
                .unwrap_or_else(|_| os::fatal("invalid seed material extent")),
        );
        material.zeroize();
        self.cache.zeroize();
        self.index = CACHE_SIZE;
        self.generated = 0;
        self.initialized = true;
    }
    pub fn derive(&mut self, source: &mut Self) {
        let mut material = [0u8; 40];
        source.bytes(&mut material);
        self.initialize_material(&mut material);
    }
    fn refill(&mut self) {
        if self.generated >= RESEED_BYTES {
            self.initialize();
        }
        keystream(
            &self.key,
            self.stream,
            u64::try_from(self.generated / 64)
                .unwrap_or_else(|_| os::fatal("invalid RNG block count")),
            &mut self.cache,
        );
        self.index = 0;
        self.generated += CACHE_SIZE;
    }
    pub fn bytes(&mut self, output: &mut [u8]) {
        if !self.initialized {
            os::fatal("uninitialized RNG")
        }
        if self.index > self.cache.len() {
            os::fatal("invalid RNG cache index")
        }
        let mut at = 0;
        while at < output.len() {
            if self.index == CACHE_SIZE {
                self.refill();
            }
            let n = core::cmp::min(CACHE_SIZE - self.index, output.len() - at);
            output[at..at + n].copy_from_slice(&self.cache[self.index..self.index + n]);
            self.index += n;
            at += n;
        }
    }
    fn word<const N: usize>(&mut self) -> [u8; N] {
        if !self.initialized {
            os::fatal("uninitialized RNG");
        }
        // Only the fixed four/eight-byte callers below instantiate this helper.
        // The byte interface retains split-cache and reseed boundary handling.
        if self.index <= CACHE_SIZE - N {
            let bytes = self.cache[self.index..self.index + N]
                .try_into()
                .unwrap_or_else(|_| os::fatal("invalid RNG word extent"));
            self.index += N;
            return bytes;
        }
        let mut bytes = [0u8; N];
        self.bytes(&mut bytes);
        bytes
    }
    pub fn u64(&mut self) -> u64 {
        u64::from_ne_bytes(self.word())
    }
    pub fn u32(&mut self) -> u32 {
        u32::from_ne_bytes(self.word())
    }
    pub fn uniform(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        // Disjoint four-byte draws retain independent choices. Rejection uses
        // the full 64-bit product; no modulo bias is introduced by narrowing.
        if let Ok(narrow) = u32::try_from(bound) {
            loop {
                let product = u64::from(self.u32()) * u64::from(narrow);
                let low = u32::try_from(product & u64::from(u32::MAX))
                    .unwrap_or_else(|_| os::fatal("invalid RNG product width"));
                if low < narrow && low < narrow.wrapping_neg() % narrow {
                    continue;
                }
                return usize::try_from(product >> 32)
                    .unwrap_or_else(|_| os::fatal("unsupported integer width"));
            }
        }
        let bound = u64::try_from(bound).unwrap_or_else(|_| os::fatal("unsupported integer width"));
        loop {
            let product = u128::from(self.u64()) * u128::from(bound);
            // Lemire rejection sampling deliberately uses both halves of the
            // 128-bit product; masking makes the low-half truncation explicit.
            let low = u64::try_from(product & u128::from(u64::MAX))
                .unwrap_or_else(|_| os::fatal("invalid RNG product width"));
            // The rejection threshold is strictly below bound. Most low
            // products already exceed bound, so avoid division in that case.
            // This accepts exactly the same words as the eager threshold.
            if low < bound && low < bound.wrapping_neg() % bound {
                continue;
            }
            return usize::try_from(product >> 64)
                .unwrap_or_else(|_| os::fatal("unsupported integer width"));
        }
    }
}
