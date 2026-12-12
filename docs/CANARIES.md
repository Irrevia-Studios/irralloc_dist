# Slab and sample canaries

irralloc reserves eight trailing bytes on a canaried nonzero small allocation.
The first byte is zero, which can stop reads that reach a C-string terminator.
The remaining 56 bits depend on the selected backend. An overwrite is detectable
when it changes those bytes and an applicable check reaches them.

| Storage state | Value and check |
| --- | --- |
| Live or reference-held slab slot | Active tag. Checked on applicable owner, reference and query paths. |
| Reclaimed shared slot | Inactive tag. Checked before leaving quarantine and before reuse. |
| Untouched or purged slot | Zero bytes checked before first use. Purge clears the initialization bitmap. |
| Guarded sample | Active tag while live. Final reclamation protects and purges the page. |
| Zero-capacity slot | Inaccessible, with no payload tag. |

Complete [access claims](TRUSTED_ACCESS.md) enable the direct active-tag lottery.
Its default is 1 in 10000, with `CONFIG_TRUSTED_CANARY_SAMPLE_RATE` from 1
through 1000000. Privileged `TRUSTED_OPT_OUT` restores eligible direct checks.
Reference-held retirement retains its active tag until reclamation under the
default lifetime policy.

## Adjacent-slot checks

`CONFIG_ADJACENT_CANARY_ALWAYS=true` selects checks at every owner release
and final counted release. Otherwise `CONFIG_ADJACENT_CANARY_SAMPLE_RATE`
selects one in N releases. The default is 10000, zero disables ordinary
selection and one always selects. Privileged mode forces selection even at
rate zero. Always, privileged and rate-one checks use no lottery draw.

One selection covers the immediate eligible neighbors under the same class
lock. Live and reference-held neighbors use active tags. Quarantined
neighbors use inactive tags. Checks stay inside the same live slab and skip
unoccupied and destructively cleared slots. Zero-capacity and one-slot slabs,
samples, large mappings and canary-disabled builds have no adjacent tags to
inspect. The check reads only reserved canary bytes.
[Release and reuse implementation](../src/slab.rs)

## Key, input and backend

Set `CONFIG_CANARY_BACKEND` at build time. The default is `siphash`.
`CONFIG_SLAB_CANARY=false` disables payload tags independently.

| Backend | Key per state | Stored value |
| --- | --- | --- |
| `siphash` | 128 bits | Selected upstream SipHash-2-4, low byte zeroed. |
| `chacha` | 256 bits | First eight tag bytes from upstream XChaCha20Poly1305 with a 24-byte nonce and empty message/associated data, low byte zeroed. |
| `xor` | 64 bits | Key XOR the input words rotated left eight bits, low byte zeroed. An explicit linear comparison backend with weaker protection. |

The encoded input is the slot address, permanent type/entry handle and
allocation nonce, each as an eight-byte little-endian word. Two independent
keys in allocator metadata distinguish active and inactive state. After
validating the previous state, a new canaried slab allocation draws a fresh
64-bit nonce from the class RNG. It remains with that allocation through
resize, held retirement and reclamation. Sample pages also draw a fresh
nonce. Fork preserves inherited keys and nonces so inherited objects still
validate, and reseeds child streams for future allocations.

Selected upstream implementations erase working key material where documented.
Compiler-created register and spill copies are outside that erasure.
[Canary implementation](../src/canary.rs) · [Source pins and backends](DEPENDENCIES.md)

## Bounded cache for small shared classes

`CONFIG_CANARY_CACHE=true` caches tags for nonzero shared slots up to 512
bytes. Private classes and larger slots derive tags directly. The cache is
built out in canary-disabled and cache-disabled builds.

| Slab capacity | Direct-indexed cache banks |
| --- | --- |
| Up to 64 slots | 128 |
| Up to 128 slots | 64 |
| Up to 256 slots | 32 |

Each hit checks slab base, type handle, slab generation, slot validity and
the requested state. A bank collision derives a new value and invalidates
the replaced bank's validity span. Recommit changes its slab identity.
The class cache has a fixed 70,664-byte enabled representation, with
demand-backed pages and no per-slab array. Private-domain class reservations
still include the fixed class representation.

An allocation validates the previous inactive state before storing the active
value. Final reclamation can record the inactive value if the slab still owns
the bank. Free never evicts another slab's bank. On a miss the protected
per-slot nonce supplies the input. Cache hits still require the actual payload
tag comparison. [Cache implementation](../src/canary_cache.rs)

## Interpret a check

Separate padding scans check recorded allocator-owned slack for nonzero bytes.
Bounds assurances may omit those scans, with privileged `TRUSTED_OPT_OUT`
restoring them. Zero writes and bytes restored before inspection leave no
evidence for a zero scan. Independent payload zeroing and write-after-free
checks still follow the build and record policy.

Sampling provides no deadline. Nonce or tag collisions remain possible.
The keyed backends store 56 variable bits. The XOR option is linear and
known input/output can disclose its corresponding state-secret bits.
Allocator metadata and key disclosure or corruption lie outside the
canary's protection boundary. [Check coverage](HARDENING.md) ·
[Benchmark controls](BENCHMARKS.md)
