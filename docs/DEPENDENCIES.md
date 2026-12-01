# Local dependency graph

The allocator, primitive and Miri fixtures resolve eighteen local Rust crates
from ten complete Git subtrees and one maintained limited SipHash
snapshot. All three lockfiles are frozen and regenerate
offline. The exact name/version/path allowlist comes from
[PROVENANCE.json](../vendor/PROVENANCE.json), checked by dependency_policy.py.

| Crate | Version | Source |
| --- | --- | --- |
| strength_reduce | 0.2.4 | [Local crate](../vendor/strength-reduce/Cargo.toml) |
| chacha20 | 0.10.2 | [Local crate](../vendor/stream-ciphers/chacha20/Cargo.toml) |
| rand_core | 0.10.1 | [Local crate](../vendor/rand-core/Cargo.toml) |
| cfg-if | 1.0.5 | [Local crate](../vendor/cfg-if/Cargo.toml) |
| zeroize | 1.9.2 | [Local crate](../vendor/rustcrypto-utils/zeroize/Cargo.toml) |
| inout | 0.2.6 | [Local crate](../vendor/rustcrypto-utils/inout/Cargo.toml) |
| block-buffer | 0.12.1 | [Local crate](../vendor/rustcrypto-utils/block-buffer/Cargo.toml) |
| ctutils | 0.4.8 | [Local crate](../vendor/rustcrypto-utils/ctutils/Cargo.toml) |
| cmov | 0.5.4 | [Local crate](../vendor/rustcrypto-utils/cmov/Cargo.toml) |
| chacha20poly1305 | 0.11.0 | [Local crate](../vendor/aeads/chacha20poly1305/Cargo.toml) |
| aead | 0.6.1 | [Local crate](../vendor/crypto-traits/aead/Cargo.toml) |
| cipher | 0.5.2 | [Local crate](../vendor/crypto-traits/cipher/Cargo.toml) |
| crypto-common | 0.2.2 | [Local crate](../vendor/crypto-traits/crypto-common/Cargo.toml) |
| universal-hash | 0.6.1 | [Local crate](../vendor/crypto-traits/universal-hash/Cargo.toml) |
| poly1305 | 0.9.1 | [Local crate](../vendor/universal-hashes/poly1305/Cargo.toml) |
| hybrid-array | 0.4.15 | [Local crate](../vendor/hybrid-array/Cargo.toml) |
| typenum | 1.20.1 | [Local crate](../vendor/typenum/Cargo.toml) |
| irralloc-siphash | 0.1.0 | [Borrowed snapshot](../vendor/irralloc-siphash/UPSTREAM.md) |

The provenance ledger records exact upstream and maintained revisions,
features and source-tree hashes. Complete subtrees retain upstream ancestry,
sibling sources and licenses. The limited SipHash adaptation retains its
selected upstream files and a file-level change record.

## Upstream cryptography

The default canary backend is the limited upstream SipHash-2-4 adaptation in
vendor/irralloc-siphash. It preserves the pinned upstream algorithm, replacing
unsafe decoding with safe arrays/iterators and adding upstream zeroize erasure.
It is no_std and forbids unsafe code. UPSTREAM.json records original and local
hashes; its AGENTS.md requires upstream comparison whenever that code changes.
Only the necessary upstream code is retained, without a full subtree import.
The snapshot's only dependency is the local zeroize crate. It exposes one-shot
byte hashing in a no_std build.

The selectable `chacha` canary backend uses the upstream `chacha20poly1305` crate's XChaCha20Poly1305 API with
empty plaintext and associated data. Owned code only encodes the fixed nonce,
calls that API and truncates the returned tag. The selected source, version and
local changes are recorded in the provenance ledger. Integration checks compare
the tag with an independently generated libsodium vector.
The explicit `xor` backend is linear and provides weaker protection than
a keyed pseudorandom function (PRF).
All choices retain independent active/inactive keys and a low zero byte.

Both ChaCha and Poly1305 select their upstream software backends. The maintained
patches remove unused x86 cpufeatures declarations and require software
selection. The strength_reduce patch uses associated constants and gates its
general division helpers to tests. See the current source deltas and revisions
in [PATCHES.md](../vendor/PATCHES.md).

Default features are disabled for AEAD allocation/randomness. The graph contains
no Rust libc, cpufeatures, getrandom, alloc/std or external registry dependency.
System libc remains a native runtime dependency. Entropy comes through the
allocator's existing OS boundary. Explicit zeroize features cover the AEAD key,
ChaCha state, Poly1305 state and cipher stream buffer. Permanent mmap-backed
state stores primitive key bytes rather than assuming upstream object layouts;
temporary upstream objects are constructed normally and erased on drop.

The rustc wrapper forbids unsafe code in irralloc-siphash, chacha20, strength_reduce,
rand_core and cfg-if even against dependency lint-cap/force-warn overrides.
It accepts explicit compiler arguments only and rejects `@path` response files
before invoking rustc, so options cannot remain hidden from the policy parser.
Upstream support crates retain their own implementation policies; they are not
silently subjected to the allocator's broad owned-code lint policy.

## Verification and updates

Dependency checks compare every applicable graph with its declared local
paths and versions. Integer oracles and published/independent vectors exercise
the selected implementations. Inactive sibling algorithms remain outside that
execution scope.

Required checks include rejection of either missing software-backend flag,
published/independent vectors, existing division/RNG oracles, combined-LTO builds,
native profiles and Miri bookkeeping checks.

Retain upstream authorship, full history and licenses when updating. Reapply only
necessary maintained selection patches, sign and sign off project-authored
commits, update the patch ledger and compare imported trees before publication.
Archive the comparison and verification results on `internal/restricted-history`.

The no_std Rust GlobalAlloc adapter has no Rust dependencies and dynamically
links the separately built DSO. Its downstream fixture adds only that local
adapter. It does not expand this allocator dependency graph. Source/runtime
license facts and external Rust tooling are listed in [third_party.md](../third_party.md).
