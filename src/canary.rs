//! Build-selected canaries with a common per-slot encoding and zero byte.
#![forbid(unsafe_code)]
#![allow(
    clippy::little_endian_bytes,
    reason = "The nonce and truncated tag have an explicit fixed little-endian encoding."
)]
use crate::{os, random::Random};
#[cfg(canary_backend = "chacha")]
use chacha20poly1305::{
    XChaCha20Poly1305,
    aead::{AeadInOut as _, KeyInit as _},
};

#[cfg(canary_backend = "siphash")]
pub const KEY_BYTES: usize = 16;
#[cfg(canary_backend = "chacha")]
pub const KEY_BYTES: usize = 32;
#[cfg(canary_backend = "xor")]
pub const KEY_BYTES: usize = 8;

// Keep keys across fork to validate inherited live and inactive slots. Future
// allocation nonces come from the separately reseeded child RNG streams.
pub struct Keys {
    active: [u8; KEY_BYTES],
    inactive: [u8; KEY_BYTES],
}
impl Keys {
    pub fn new(source: &mut Random) -> Self {
        let mut keys = Self {
            active: [0; KEY_BYTES],
            inactive: [0; KEY_BYTES],
        };
        source.bytes(&mut keys.active);
        source.bytes(&mut keys.inactive);
        keys
    }
    pub fn value(&self, address: usize, type_handle: usize, generation: u64, active: bool) -> u64 {
        // Exact, injective 24-byte encoding; public address/type data is not
        // treated as key material. No hashing, rounds or MAC implementation here.
        let words = [
            u64::try_from(address)
                .unwrap_or_else(|_| os::fatal("unsupported canary address width")),
            u64::try_from(type_handle)
                .unwrap_or_else(|_| os::fatal("unsupported canary type width")),
            generation,
        ];
        let mut nonce = [0u8; 24];
        for (output, word) in nonce.as_chunks_mut::<8>().0.iter_mut().zip(words) {
            output.copy_from_slice(&word.to_le_bytes());
        }
        value(if active { &self.active } else { &self.inactive }, nonce)
    }
}

/// The low-address byte is zero on the supported little-endian target.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "All selected key sizes use a borrowed API to avoid extra secret copies."
)]
pub fn value(key: &[u8; KEY_BYTES], input: [u8; 24]) -> u64 {
    derive(key, input) & !0xff
}

#[cfg(canary_backend = "siphash")]
fn derive(key: &[u8; KEY_BYTES], input: [u8; 24]) -> u64 {
    irralloc_siphash::hash(key, &input)
}

#[cfg(canary_backend = "xor")]
#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "Keep the XOR key borrowed, consistently with the other backends."
)]
fn derive(key: &[u8; KEY_BYTES], input: [u8; 24]) -> u64 {
    // Explicitly selected linear comparison backend, not a keyed PRF.
    // Known inputs and one leaked value expose the corresponding secret bits.
    let mut output = u64::from_le_bytes(*key);
    for word in input.as_chunks::<8>().0 {
        // Keep the low address bits above the reserved termination byte.
        output ^= u64::from_le_bytes(*word).rotate_left(8);
    }
    output
}

#[cfg(canary_backend = "chacha")]
fn derive(key: &[u8; KEY_BYTES], input: [u8; 24]) -> u64 {
    let output = tag(key, input);
    u64::from_le_bytes(
        *output
            .first_chunk::<8>()
            .unwrap_or_else(|| os::fatal("invalid upstream canary tag extent")),
    )
}

/// Authenticate the fixed empty plaintext/AAD with the upstream extended-nonce
/// API. Rechecking a canary recomputes the identical message, never encrypts
/// distinct payloads under a reused nonce. The upstream object erases its key.
#[cfg(canary_backend = "chacha")]
pub fn tag(key: &[u8; 32], nonce: [u8; 24]) -> [u8; 16] {
    let cipher = XChaCha20Poly1305::new(key.into());
    let empty: &mut [u8] = &mut [];
    cipher
        .encrypt_inout_detached(&nonce.into(), &[], empty.into())
        .unwrap_or_else(|_| os::fatal("upstream empty-message canary authentication failed"))
        .into()
}
