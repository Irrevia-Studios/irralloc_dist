//! Verify range sampling and cache transitions with a modeled stream source.

extern crate self as chacha20;
extern crate self as zeroize;

#[allow(
    dead_code,
    reason = "The harness selects operations from the production module."
)]
#[path = "../../src/random.rs"]
mod random;

mod os {
    use super::{SEEDS, TRACE_CACHE};
    use core::sync::atomic::Ordering::Relaxed;

    pub fn seed(bytes: &mut [u8]) {
        assert_eq!(bytes.len(), 40);
        if TRACE_CACHE.load(Relaxed) {
            let epoch = SEEDS.fetch_add(1, Relaxed) + 1;
            bytes[0] = u8::try_from(epoch).unwrap();
            bytes[32..].copy_from_slice(&epoch.to_le_bytes());
        }
    }

    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }
}

pub mod rand_core {
    pub trait SeedableRng {
        fn from_seed(seed: [u8; 32]) -> Self;
    }

    pub trait Rng {
        fn fill_bytes(&mut self, output: &mut [u8]);
    }
}

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use rand_core::{Rng, SeedableRng};

static FIRST: AtomicU64 = AtomicU64::new(0);
static TRACE_CACHE: AtomicBool = AtomicBool::new(false);
static SEEDS: AtomicU64 = AtomicU64::new(0);
static BLOCKS: AtomicU64 = AtomicU64::new(0);

pub struct ChaCha8Rng {
    first_key_byte: u8,
    stream: u64,
    word: u128,
}

impl SeedableRng for ChaCha8Rng {
    fn from_seed(seed: [u8; 32]) -> Self {
        Self {
            first_key_byte: seed[0],
            stream: 0,
            word: 0,
        }
    }
}

impl Rng for ChaCha8Rng {
    fn fill_bytes(&mut self, output: &mut [u8]) {
        if TRACE_CACHE.load(Relaxed) {
            assert_eq!(output.len(), 1024);
            let call = BLOCKS.fetch_add(1, Relaxed);
            let epoch = call / 256 + 1;
            assert_eq!(SEEDS.load(Relaxed), epoch);
            assert_eq!(self.stream, epoch);
            assert_eq!(u64::from(self.first_key_byte), epoch);
            assert_eq!(self.word, u128::from(call % 256) * 256);
            output[0] = u8::try_from(call % 256).unwrap();
            output[1023] = 0xfe;
            return;
        }
        assert!(output.len() >= 16);
        output[..8].copy_from_slice(&FIRST.load(Relaxed).to_ne_bytes());
        output[8..16].copy_from_slice(&u64::MAX.to_ne_bytes());
    }
}

impl ChaCha8Rng {
    pub fn set_stream(&mut self, stream: u64) {
        self.stream = stream;
    }
    pub fn set_word_pos(&mut self, word: u128) {
        self.word = word;
    }
}

pub trait Zeroize {
    fn zeroize(&mut self);
}

impl<const N: usize> Zeroize for [u8; N] {
    fn zeroize(&mut self) {
        *self = [0; N];
    }
}

impl Zeroize for u64 {
    fn zeroize(&mut self) {
        *self = 0;
    }
}

#[kani::proof]
fn bounds_zero_and_one_need_no_random_word() {
    let mut rng = random::Random::empty();
    let bound = usize::from(kani::any::<bool>());
    assert_eq!(rng.uniform(bound), 0);
}

#[kani::proof]
#[kani::unwind(4)]
fn narrow_sampling_rejects_the_biased_low_product() {
    let draw: u32 = kani::any();
    let bound = 2 + usize::from(kani::any::<u8>());
    // On the supported little-endian target the next u32 draw is all ones.
    FIRST.store(u64::from(draw) | (u64::from(u32::MAX) << 32), Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();

    let radix = 1u64 << 32;
    let product = u64::from(draw) * bound as u64;
    let accepted = if product % radix < radix % bound as u64 {
        u64::from(u32::MAX) * bound as u64
    } else {
        product
    };
    assert_eq!(rng.uniform(bound), (accepted / radix) as usize);
}

#[kani::proof]
#[kani::unwind(4)]
fn wide_sampling_rejects_the_biased_low_product() {
    let draw: u64 = kani::any();
    FIRST.store(draw, Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();

    let bound = (1u64 << 32) + 1;
    let radix = 1u128 << 64;
    let product = u128::from(draw) * u128::from(bound);
    let accepted = if product % radix < radix % u128::from(bound) {
        u128::from(u64::MAX) * u128::from(bound)
    } else {
        product
    };
    assert_eq!(rng.uniform(bound as usize), (accepted / radix) as usize);
}

#[kani::proof]
#[kani::unwind(4)]
fn read_across_a_refill_consumes_the_old_tail_before_the_new_block() {
    TRACE_CACHE.store(true, Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();
    rng.bytes(&mut [0; 1023]);
    assert_eq!(BLOCKS.load(Relaxed), 1);

    let mut bytes = [0; 2];
    rng.bytes(&mut bytes);
    assert_eq!(bytes, [0xfe, 1]);
    assert_eq!(BLOCKS.load(Relaxed), 2);
    assert_eq!(SEEDS.load(Relaxed), 1);
}

#[kani::proof]
#[kani::unwind(258)]
fn the_refill_after_the_epoch_limit_restarts_with_a_new_seed() {
    TRACE_CACHE.store(true, Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();
    let mut cache = [0; 1024];

    for _ in 0..256 {
        rng.bytes(&mut cache);
    }
    assert_eq!(BLOCKS.load(Relaxed), 256);
    assert_eq!(SEEDS.load(Relaxed), 1);

    let mut first = [0xff];
    rng.bytes(&mut first);
    assert_eq!(first, [0]);
    assert_eq!(BLOCKS.load(Relaxed), 257);
    assert_eq!(SEEDS.load(Relaxed), 2);
}
