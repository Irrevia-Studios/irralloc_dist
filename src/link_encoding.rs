//! Positional masking for detached metadata free-list links.
//!
//! This is noncryptographic obfuscation, not authentication. Disclosure of the
//! link's storage page reveals its mask. Decoded links still require the normal
//! metadata range/alignment checks before publication or dereference.
#![forbid(unsafe_code)]

/// Encode a next address using the page containing its link storage.
pub const fn encode(storage: usize, next: usize) -> usize {
    next ^ (storage >> 12)
}

/// Decode a link, including an encoded null, using that same storage address.
pub const fn decode(storage: usize, encoded: usize) -> usize {
    encoded ^ (storage >> 12)
}
