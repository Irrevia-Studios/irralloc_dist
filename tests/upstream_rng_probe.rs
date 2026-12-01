//! Reproduce an unused upstream getter's overflow-check failure near wrap.
#![forbid(unsafe_code)]
use chacha20::{
    ChaCha8Rng,
    rand_core::{Rng, SeedableRng},
};
fn main() {
    let mut rng = ChaCha8Rng::from_seed([0; 32]);
    rng.set_word_pos(u128::from(u64::MAX) * 16);
    let _ = rng.next_u32();
    println!("{}", rng.get_block_pos());
}
