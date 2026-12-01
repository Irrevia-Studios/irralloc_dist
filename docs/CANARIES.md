# Slot canaries

A canary is an eight-byte value reserved after the usable bytes of a small
allocation. irralloc compares it during covered operations to detect overwrites
that reach those bytes. Each slab contains equal-sized slots, and the allocator
uses distinct active and inactive canary values for live and reclaimed slots.

At final reclamation, shared slots receive an inactive canary. The allocator
checks it before quarantine release and reuse. Held references keep the active
canary until reclamation.

Complete [compiler/caller access assurances](TRUSTED_ACCESS.md) select a fresh
lottery for otherwise applicable direct active-canary checks in slab and sampled
lookups. `CONFIG_TRUSTED_CANARY_SAMPLE_RATE` defaults to 10000; valid values
are 1 through 1000000, and one checks every eligible lookup. Incomplete or absent
claims keep ordinary direct checks. Privileged mode honors the lottery unless
TRUSTED_OPT_OUT was selected at activation.
Inactive checks, canary writes and the adjacent-check rules below are unchanged.
Sampling has no guaranteed detection deadline and does not verify the claims.

Adjacent checking has two build settings. `CONFIG_ADJACENT_CANARY_ALWAYS=true`
checks on every owner release and final counted-reference release; it defaults
to false. Otherwise `CONFIG_ADJACENT_CANARY_SAMPLE_RATE` selects one release in N,
defaulting to 10000. Rate one checks every release and rate zero disables ordinary
sampling. A single unbiased lottery selects both eligible neighbors. Privileged
mode always checks, overriding both settings, including an ordinary rate of zero.
Always, privileged and rate-one selection consume no lottery randomness.

Each selected release checks the two immediate occupied neighbors in the same
live slab. Ordinary and retained neighbors use
their active tags; quarantined neighbors use their inactive tags. Both slab
edges are bounded. Unused slots and destructively cleared retirement are skipped
because their pages may be protected or purged. Zero-capacity and one-slot slabs,
sampled pages and large mappings have no adjacent-slot scan. These checks run
under the owning class lock and read only reserved canary bytes, which application
payload access must not modify. Existing own-slot, quarantine-release and reuse
checks remain in force. Corruption is detectable only when a covered check runs;
this does not scan payloads or neighboring slabs. Canary-disabled builds contain
no adjacent tags to inspect; privileged mode overrides the two adjacency settings,
while the existing geometry and accessible-storage rules still apply.

| Storage state | Canary behavior |
| --- | --- |
| Live or held by references | Active value checked by applicable exact-base and checked slab-query operations, with a direct-check lottery for complete access claims. |
| Reclaimed shared slot | Inactive value checked before release and reuse. |
| Untouched or physically purged slot | Zero bytes checked before first use; purge clears the initialization bitmap. |
| Guarded sampled page | Active value while live; final release protects and purges the page. |
| Zero-capacity slot | Inaccessible; no payload canary. |

With `CONFIG_SLAB_CANARY=true`, nonzero small allocations reserve eight trailing
bytes. Both active and inactive values start with a zero byte, retaining the
termination byte used to mitigate unterminated C-string overflows. The other
56 bits depend on the build-selected backend below.

## Derivation

`CONFIG_CANARY_BACKEND` is exactly `siphash`, `chacha` or `xor`; the default is
`siphash`. Invalid values fail the build. Selection is fixed for the library,
not a runtime environment or application API. `CONFIG_SLAB_CANARY=false` still
disables payload canaries independently.

| Backend | Independent key per state | Derivation |
| --- | --- | --- |
| siphash (default) | 128 bits | Borrowed upstream SipHash-2-4 over the 24-byte input; low output byte cleared. |
| chacha | 256 bits | Upstream XChaCha20Poly1305 with the input as nonce, empty plaintext and associated authenticated data (AAD); first eight tag bytes with low byte cleared. |
| xor | 64 bits | Key XOR each input word rotated left eight bits; low byte cleared. Linear, explicitly weaker comparison option. |

Two independently generated keys select active and inactive states. They are
initialized before allocator state publication and stored in allocator metadata.
The SipHash snapshot erases its working state and decoded key words through
upstream zeroize. The ChaCha path retains enabled upstream erasure. Erasure does
not guarantee removal of every compiler-created register or spill copy.

All backends receive the same explicit 24-byte encoding:

| Bytes | Value |
| --- | --- |
| 0–7 | Slot address, little-endian. |
| 8–15 | Permanent interned type/entry record handle, little-endian. |
| 16–23 | Allocation nonce, little-endian. |

Addresses and type data are public inputs. ChaCha rechecks recompute the tag for
the same empty message. The class RNG supplies allocation nonces.

Exact source pins and local changes are recorded in
[DEPENDENCIES.md](DEPENDENCIES.md) and the provenance ledger. ChaCha and Poly1305
use their upstream software backends. The limited SipHash adaptation lives in
[vendor/irralloc-siphash](../vendor/irralloc-siphash/UPSTREAM.md), with source
attribution, retained licenses and required upstream-comparison guidance. It is
no_std and forbids unsafe code.

## Reclamation and fork

Inactive values are written at actual final reclamation. Payload zero checks
and dirty-slot zero-on-allocation remain separate. Purge resets the canary
initialization bitmap, including one-slot slabs still in quarantine.

Every nonzero slab allocation draws a fresh 64-bit nonce from the existing class
RNG after validating the previous inactive tag and payload. Protected metadata
retains that nonce through live use, in-place resize, held retirement and final
reclamation. Reuse refreshes it even when the address, type and slab incarnation
stay the same. This adds eight bytes per canaried slot; zero-capacity and
canary-disabled classes omit the nonce array. Slab recommit also changes its
separate cache-bank incarnation identifier.

Sampled pages receive a fresh nonce per allocation and retain no accessible
inactive canary after final protection/purge. Large mappings use their existing
guard and protection rules.

Fork preserves keys and existing nonces so inherited slots still validate.
Child RNG streams reseed for future nonces. Parent and child therefore share
canary values for inherited storage.

## Small shared-class cache

`CONFIG_CANARY_CACHE=true` enables a bounded cache for shared classes with
nonzero slot size through 512 bytes. Private isolation domains and larger classes
always derive tags directly. `CONFIG_CANARY_CACHE=false` disables the cache.

The cache belongs to the class. Slabs with up to 64, 128 or 256 slots use
128, 64 or 32 directly indexed banks, respectively. Each slot stores its current
tag and an active/inactive state bit. A hit checks the full slab base, stored
type handle, slab generation, validity and requested state. A bank collision
causes a miss and lazy replacement. Replacement clears only that bank's
8/16/32-byte validity span; stale tags and state bits cannot satisfy a hit.
Slot and bank indexing remain checked. The selected canary backend derives
all tags.

Slab metadata contains no cache array. The enabled class cache has a fixed
70,664-byte representation, independent of slab/type count. Its backing belongs
to existing class metadata; untouched array pages remain demand backed. Larger
classes and private domains never access its tag banks. The disabled cache is
zero sized. Private-domain class reservations still include the fixed Class
representation, but no per-slab cache storage is reserved or committed.

Allocation validates the old inactive tag and payload before installing a new
nonce and caching the new active value for the selected slot. Other slots keep
their current values. Final reclamation derives the inactive value when needed
and remembers it only if the same slab still owns its bank; release does not
evict a different bank owner. A later reuse validates that inactive state before
replacing it with the next allocation's active value. Missing or wrong-state
entries derive the required value from the protected per-slot nonce. Preparation
does not precompute an inactive value that could be evicted before reclamation.
Payload comparisons, untouched/purged zero-canary
checks, zeroing, quarantine, reference-held reclamation and ownership rules remain
in place. Recommit changes the bank identity. Fork retains existing keys, nonces
and banks; future allocations refresh their selected states normally. Sampled
allocations keep their separate canary storage.

Metadata disclosure/corruption remains outside the canary protection boundary.
The cache adds stored tag material within that boundary. Bounds and memory costs
are explicit; workload benefits require measurement.

## Limits

Allocator-owned class and mapping padding is zeroed and checked against its
recorded retained boundary. Bounds-assured records may skip padding scans, with
privileged TRUSTED_OPT_OUT restoring them. Padding checks detect nonzero bytes
at inspection time. A zero store or a write restored before inspection leaves
no evidence. Hardware tagging supplies no padding-check exemption.

Canaries detect overwrites that reach their reserved bytes. Checked slab queries apply
the active-canary policy. Guessing resistance is limited by the 56-bit
output for the keyed backends. XOR is linear: known inputs and one leaked value
reveal the corresponding state secret bits, allowing prediction for other slots.
Its rotation keeps low slot-address bits above the reserved zero byte. XOR
remains linear. Fresh allocation nonces remove deterministic repetition on
ordinary slot reuse. Random nonce collisions and 56-bit tag collisions remain
possible; this does not guarantee unique values. Active and inactive states use
separate keys and retain their value throughout one allocation's lifetime.
Arbitrary metadata/key disclosure or corruption is outside this protection.
