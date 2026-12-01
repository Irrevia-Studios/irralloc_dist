// Copyright 2012-2015 The Rust Project Developers. See COPYRIGHT.
// Copyright 2016-2026 Frank Denis. Licensed under Apache-2.0 OR MIT (COPYING).
// Adapted from jedisct1/rust-siphash, revision recorded in UPSTREAM.json.
// Maintained one-shot adaptation with safe decoding and state erasure.
#![no_std]
#![forbid(unsafe_code)]

use zeroize::Zeroize as _;

// No Copy/Clone: there is one explicit working state to erase on drop.
struct State {
    v0: u64,
    v1: u64,
    v2: u64,
    v3: u64,
}

impl State {
    fn new(key: &[u8; 16]) -> Self {
        let mut words = [0u64; 2];
        for (word, bytes) in words.iter_mut().zip(key.as_chunks::<8>().0) {
            *word = u64::from_le_bytes(*bytes);
        }
        let state = Self {
            v0: words[0] ^ 0x736f6d6570736575,
            v1: words[1] ^ 0x646f72616e646f6d,
            v2: words[0] ^ 0x6c7967656e657261,
            v3: words[1] ^ 0x7465646279746573,
        };
        words.zeroize();
        state
    }

    // Upstream common.rs compress! with the same operation/rotation order.
    #[inline]
    fn round(&mut self) {
        self.v0 = self.v0.wrapping_add(self.v1);
        self.v1 = self.v1.rotate_left(13);
        self.v1 ^= self.v0;
        self.v0 = self.v0.rotate_left(32);
        self.v2 = self.v2.wrapping_add(self.v3);
        self.v3 = self.v3.rotate_left(16);
        self.v3 ^= self.v2;
        self.v0 = self.v0.wrapping_add(self.v3);
        self.v3 = self.v3.rotate_left(21);
        self.v3 ^= self.v0;
        self.v2 = self.v2.wrapping_add(self.v1);
        self.v1 = self.v1.rotate_left(17);
        self.v1 ^= self.v2;
        self.v2 = self.v2.rotate_left(32);
    }

    #[inline]
    fn absorb(&mut self, word: u64) {
        self.v3 ^= word;
        self.round();
        self.round();
        self.v0 ^= word;
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.v0.zeroize();
        self.v1.zeroize();
        self.v2.zeroize();
        self.v3.zeroize();
    }
}

/// Upstream SipHash-2-4's one-shot 64-bit byte hash with safe input decoding.
/// The caller supplies a random key; default/zero-key construction is absent.
#[must_use]
pub fn hash(key: &[u8; 16], message: &[u8]) -> u64 {
    let mut state = State::new(key);
    let (blocks, tail) = message.as_chunks::<8>();
    for block in blocks {
        state.absorb(u64::from_le_bytes(*block));
    }
    let mut last = (message.len() as u64 & 0xff) << 56;
    for (index, byte) in tail.iter().enumerate() {
        last |= u64::from(*byte) << (index * 8);
    }
    state.absorb(last);
    state.v2 ^= 0xff;
    state.round();
    state.round();
    state.round();
    state.round();
    state.v0 ^ state.v1 ^ state.v2 ^ state.v3
}
