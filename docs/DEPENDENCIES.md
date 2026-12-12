# Verify the frozen Rust dependency graph

The allocator, primitive fixtures and Miri fixtures each resolve eighteen
local crates offline. The [provenance ledger](../vendor/PROVENANCE.json)
records name, version, path and source revisions for ten complete subtrees
and one maintained SipHash snapshot. [dependency_policy.py](../dependency_policy.py)
uses that ledger as the graph allowlist. The lockfiles for all three
manifests must match it.

| Crate | Version | Source |
| --- | --- | --- |
| strength_reduce | 0.2.4 | [Local crate](../vendor/strength-reduce/Cargo.toml) |
| chacha20 | 0.10.2 | [Local crate](../vendor/stream-ciphers/chacha20/Cargo.toml) |
| rand_core | 0.10.1 | [Local crate](../vendor/rand-core/Cargo.toml) |
| cfg-if | 1.0.5 | [Local crate](../vendor/cfg-if/Cargo.toml) |
| zeroize | 1.9.2 | [Local crate](../vendor/rustcrypto-utils/zeroize/Cargo.toml) |
| inout | 0.2.6 | [Local crate](../vendor/rustcrypto-utils/inout/Cargo.toml) |
| block-buffer | 0.12.2 | [Local crate](../vendor/rustcrypto-utils/block-buffer/Cargo.toml) |
| ctutils | 0.4.9 | [Local crate](../vendor/rustcrypto-utils/ctutils/Cargo.toml) |
| cmov | 0.5.4 | [Local crate](../vendor/rustcrypto-utils/cmov/Cargo.toml) |
| chacha20poly1305 | 0.11.0 | [Local crate](../vendor/aeads/chacha20poly1305/Cargo.toml) |
| aead | 0.6.1 | [Local crate](../vendor/crypto-traits/aead/Cargo.toml) |
| cipher | 0.5.2 | [Local crate](../vendor/crypto-traits/cipher/Cargo.toml) |
| crypto-common | 0.2.2 | [Local crate](../vendor/crypto-traits/crypto-common/Cargo.toml) |
| universal-hash | 0.6.1 | [Local crate](../vendor/crypto-traits/universal-hash/Cargo.toml) |
| poly1305 | 0.9.1 | [Local crate](../vendor/universal-hashes/poly1305/Cargo.toml) |
| hybrid-array | 0.4.16 | [Local crate](../vendor/hybrid-array/Cargo.toml) |
| typenum | 1.20.1 | [Local crate](../vendor/typenum/Cargo.toml) |
| irralloc-siphash | 0.1.0 | [Borrowed snapshot](../vendor/irralloc-siphash/UPSTREAM.md) |

Complete sibling source trees and original notices accompany the active crates.
Only the frozen graph enters these builds. System libc is a native runtime
dependency. The graph contains no Rust libc, cpufeatures, getrandom, alloc/std
or registry dependency. The path-only Rust global-allocator adapter has
no Rust dependencies and links the separately built shared library.
[Adapter manifest](../rust/irralloc-allocator/Cargo.toml)

## Identify the active implementations

| Use | Selected implementation |
| --- | --- |
| Default canary | The maintained no_std one-shot SipHash-2-4 snapshot from siphasher 1.0.5, with safe decoding and upstream zeroize. |
| Optional ChaCha canary | Upstream XChaCha20Poly1305 with empty plaintext and associated data, using only input encoding and output truncation in owned code. |
| Optional XOR canary | Explicit weaker linear backend. |
| Allocation randomness | Upstream software ChaCha8 with entropy supplied through the Linux boundary. |
| Division and secret erasure | The maintained strength_reduce selection and upstream zeroize. |

Both ChaCha and Poly1305 require software selection. Their maintained
patches remove unused x86 cpufeatures dependencies and reject other
backends. The strength_reduce patch uses associated constants and keeps
its general helper path under test configuration.
[Maintained patches](../vendor/PATCHES.md) · [Borrowed SipHash source record](../vendor/irralloc-siphash/UPSTREAM.md)

The graph disables default AEAD allocation/randomness features. Selected
zeroize features cover AEAD, cipher and RNG working state. Persistent
mapped state retains primitive key data and instantiates upstream objects
where used. The compiler wrapper forbids unsafe code in the active
SipHash, ChaCha20, strength_reduce, rand_core and cfg-if crates. It
overrides incompatible lint options and rejects argument response files.
Other upstream crates keep their own implementation policy.
[Compiler wrapper](../rustc_policy.py)

## Review an update

Compare imported trees and local patch paths with the ledger. Preserve
upstream authorship, complete history, notices and applicable licenses.
Regenerate the root, primitive and Miri graphs offline when applicable.
Check exact paths and versions, both missing-software-flag rejection
cases, the published and independent vectors, integer/RNG oracles and
affected native or interpreter profiles. The ChaCha canary already has a
libsodium-derived comparison vector. Inactive sibling algorithms are
outside the executed scope.

Record changed sources and verification with the affected revisions.
Sign and sign off project-authored vendor patch commits and retain the
comparison evidence in `internal/restricted-history`.
[License policy](LICENSING.md) · [Development checks](../tests/development_check.py) ·
[Verification](VERIFICATION.md)
