//! Verify the production tag input, key selection and reserved zero byte.

extern crate self as irralloc_siphash;

#[path = "../../src/canary.rs"]
mod canary;

mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}");
    }
}

mod random {
    pub struct Random {
        pub first: [u8; 16],
        pub second: [u8; 16],
        pub reads: u8,
    }

    impl Random {
        pub fn bytes(&mut self, output: &mut [u8]) {
            let key = match self.reads {
                0 => &self.first,
                1 => &self.second,
                _ => panic!("too many key draws"),
            };
            self.reads += 1;
            output.copy_from_slice(key);
        }
    }
}

use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

static INPUT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static KEY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static RESULT: AtomicU64 = AtomicU64::new(0);

// Model the upstream hash without making claims about its cryptographic output.
pub fn hash(key: &[u8; 16], input: &[u8]) -> u64 {
    assert_eq!(input.len(), 24);
    for (word, expected) in input.as_chunks::<8>().0.iter().zip(&INPUT) {
        assert_eq!(u64::from_le_bytes(*word), expected.load(Relaxed));
    }
    for (word, expected) in key.as_chunks::<8>().0.iter().zip(&KEY) {
        assert_eq!(u64::from_le_bytes(*word), expected.load(Relaxed));
    }
    RESULT.load(Relaxed)
}

#[kani::proof]
#[kani::unwind(5)]
fn tag_passes_the_complete_tuple_and_selected_key() {
    let address: usize = kani::any();
    let handle: usize = kani::any();
    let generation: u64 = kani::any();
    let active: bool = kani::any();
    let result: u64 = kani::any();
    let mut rng = random::Random {
        first: kani::any(),
        second: kani::any(),
        reads: 0,
    };

    for (cell, value) in INPUT
        .iter()
        .zip([address as u64, handle as u64, generation])
    {
        cell.store(value, Relaxed);
    }
    let key = if active { &rng.first } else { &rng.second };
    for (cell, word) in KEY.iter().zip(key.as_chunks::<8>().0) {
        cell.store(u64::from_le_bytes(*word), Relaxed);
    }
    RESULT.store(result, Relaxed);

    let keys = canary::Keys::new(&mut rng);
    assert_eq!(rng.reads, 2);
    let tag = keys.value(address, handle, generation, active);
    assert_eq!(tag.to_le_bytes()[0], 0);
    assert_eq!(tag >> 8, result >> 8);
}
