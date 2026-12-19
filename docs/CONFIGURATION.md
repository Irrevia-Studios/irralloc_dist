# Build options and limits

Set `CONFIG_*` variables before running `build.py`. The options are fixed
in the resulting shared library. Booleans use exactly `true` or `false`.
Numeric settings are unsigned decimal counts or bytes. Unknown options
are rejected. Verification restores the recorded configuration.

## Address space and placement

| Option | Default | Valid values and effect |
| --- | --- | --- |
| CONFIG_N_ARENA | 4 | 1–256 arenas. |
| CONFIG_CLASS_REGION_SIZE | 34359738368 | 32 MiB–1 TiB of page-aligned usable space per class per arena. The reservation is twice the usable extent. |
| CONFIG_EXTENDED_SIZE_CLASSES | true | 49 classes through 128 KiB. False selects 37 through 16 KiB. Nonzero small requests include built-in canary bytes when enabled. |
| CONFIG_LARGE_SIZE_CLASSES | true | Four-per-doubling rounding. False rounds to pages. |
| CONFIG_TYPE_METADATA_REGION_SIZE | 34359738368 | Page-aligned 4 KiB–32 GiB type metadata pool. |
| CONFIG_ISOLATED_TYPES_MAX | 16 | 0–256 permanent private selections. Zero disables new selection. |
| CONFIG_ISOLATED_REGION_SIZE | 2097152 | Page-aligned usable space of 128 KiB–1 GiB per private class. |
| CONFIG_ISOLATED_VA_BUDGET | 67108864 | 0–1 TiB across private reservations, guards and metadata. Zero disables new selection. |

The default shared reservation is 12.25 TiB of virtual address space.
It commits physical pages on demand. Shared regions, metadata, guards, private
regions, sampling and policy reservations must fit the 128 TiB compile-time
budget. Valid options may exceed it in combination. Contiguous virtual holes,
process limits and application mappings also affect deployment. Large table
capacity scales with the configured backing and compiled record stride.

Type records, canonical text and type/class lists are permanent. Exhausted
records or list heads return `ENOMEM`. Manual, counted and privileged
slabs attach four-byte reference entries lazily. If the first explicit
reference call needs a count array and the pool is exhausted, it aborts.
Detached arrays recycle after whole-slab release. [Architecture](ARCHITECTURE.md)

## Slab reclaim, checks and zeroing

| Option | Default | Valid values and effect |
| --- | --- | --- |
| CONFIG_ZERO_ON_FREE | true | Clears usable slab bytes at final reclamation. |
| CONFIG_ZERO_ON_ALLOC | false | With zero-on-free off, clears reused dirty slab bytes before return. Fresh OS-zeroed storage needs no additional write. |
| CONFIG_WRITE_AFTER_FREE_CHECK | true | Tests cleared bytes on slab reuse. Requires zero-on-free. |
| CONFIG_SLAB_CANARY | true | Reserves eight bytes with a leading zero for active and inactive tags. |
| CONFIG_CANARY_BACKEND | siphash | Select `siphash`, `chacha` or the weaker linear `xor` backend. |
| CONFIG_CANARY_CACHE | true | Small shared-slot tag cache through 512 bytes. Private and larger slots derive tags directly. |
| CONFIG_ADJACENT_CANARY_ALWAYS | false | Select eligible neighbors on every owner or final reference release. Privileged mode also forces them. |
| CONFIG_ADJACENT_CANARY_SAMPLE_RATE | 10000 | Otherwise choose one release in N. One always selects and zero disables ordinary selection. |
| CONFIG_TRUSTED_CANARY_SAMPLE_RATE | 10000 | 1–1000000. Selects eligible direct-canary and write-after-free checks with probability 1/N for the applicable access assurances. Privileged `TRUSTED_OPT_OUT` forces eligible checks. |
| CONFIG_SLOT_RANDOMIZE | true | Uniform selection among unused slots. False takes the first unused slot. |
| CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH | 1 | Random-stage multiplier, zero or a power of two through 65536. |
| CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH | 1 | FIFO multiplier, zero or a power of two through 65536. Zero bypasses the stage. |
| CONFIG_SLAB_QUARANTINE_MIN_LENGTH | 16 | Enabled FIFO minimum, zero or a power of two through 65536. |
| CONFIG_FREE_SLABS_MIN_REUSE_DELAY | 16 | Minimum empty-slab age, 0–65536 class operations. |
| CONFIG_FREE_SLABS_QUARANTINE_RANDOM_LENGTH | 32 | Random protected empty-slab stage, 0–65536. |
| CONFIG_SLAB_SELECTION_WINDOW | 8 | 1–64 eligible candidates. |
| CONFIG_GUARD_SLABS_INTERVAL | 1 | Maximum fresh usable run between inaccessible slabs. At least 1. |

An enabled slot stage scales its multiplier by
`2^(maximum class shift - floor(log2(class size)))`. The FIFO uses the
larger of that result and its configured minimum. Its delay counts later
reclamations in the class. Empty-slab age counts class operations modulo
2^64. A slab retained for a whole counter period can appear young again.
Disabling the random empty-slab stage leaves the protected empty-slab FIFO
available.

Private classes budget the slot random stage, slot FIFO and protected
empty-slab random stage in that order, after guards and one spare slot.
Configured values can therefore exceed effective lengths there. A larger
quarantine can increase metadata and committed memory.

Slab metadata keeps the requested and retained padding lengths in four
bytes per slot and the nonce in eight more bytes for canaried nonzero
classes. Samples and large mappings record requested sizes independently
of capacity. Padding initialization and validation have their own contract.
Bounds assurances can omit padding scans. Privileged trusted opt-out restores
them. [Canaries](CANARIES.md) · [Access assurances](TRUSTED_ACCESS.md)

The default reference model keeps contents until final release. Destructive
retirement and allowances change that path only when explicitly selected.
Disabling both zeroing options can expose previous payload bytes on reuse.
Hardware tagging alone does not erase them. Calloc always zeroes the
requested extent. [Lifetime policies](RUNTIME_POLICY.md)

## Large allocations and guarded samples

| Option | Default | Valid values and effect |
| --- | --- | --- |
| CONFIG_GUARD_SIZE_DIVISOR | 2 | At least 1. Controls large randomized guard extent. |
| CONFIG_REGION_QUARANTINE_RANDOM_LENGTH | 256 | 0–65536 random delayed-unmap entries. |
| CONFIG_REGION_QUARANTINE_QUEUE_LENGTH | 1024 | 0–65536 FIFO entries. |
| CONFIG_REGION_QUARANTINE_SKIP_THRESHOLD | 33554432 | Ordinary large allocations bypass mapping quarantine when their current rounded allocation size meets this threshold. Guard pages and retained reservation space do not count toward it. |
| CONFIG_GUARDED_SAMPLE_RATE | 10000 | Eligible attempt probability 1/N. Zero disables and one forces attempts. |
| CONFIG_GUARDED_SLOTS | 128 | 0–65536 sample slots. |
| CONFIG_GUARDED_QUARANTINE_LENGTH | 64 | Protected sample FIFO. Zero is allowed. A positive length must be smaller than the slot count. |

A full sample pool or recoverable setup failure uses the matching shared
slab route. [Sample eligibility and fallback](ISOLATION.md#read-a-guarded-sample-result)

## Kernel and process startup

| Option | Default | Effect |
| --- | --- | --- |
| CONFIG_SELF_INIT | true | Early allocator-state constructor. False defers allocator state. Shared policy is established early in both modes. |
| CONFIG_SEAL_METADATA | true | Try MPK and fall back to ordinary protection on opportunistic failure. |
| CONFIG_ENFORCE_METADATA | false | Require MPK even when `CONFIG_SEAL_METADATA` is false. |
| CONFIG_GVISOR_COMPAT | true | Permit specific diagnosed exceptions after recognizing the official marker. |
| CONFIG_KERNEL_GUARDS | true | Advise bounded kernel guard markers on permanent inaccessible ranges. |
| CONFIG_LABEL_MEMORY | false | Request mapping names. Unsupported naming emits one warning. |
| CONFIG_STATS | false | Enable approximate `mallinfo2` and `malloc_info` statistics. `mallinfo` remains zero. |

With both metadata switches false the allocator makes no MPK attempt.
Required protection errors and established-key access errors retain their
fatal behavior. New storage can fail recoverably with `ENOMEM` where
specified. Kernel guard advice covers whole ranges through 64 KiB and
boundary pages for larger ranges, excluding user and held-retired pages.
Unsupported advice leaves `PROT_NONE` in force.

Shared policy still requires sealed non-executable memory files on ordinary
Linux. Its guarded read and write reservations total 24 KiB. Fork inherits
the 12 KiB read reservation. Random high address hints are nonfixed, with a
NULL-hint retry on error. Kernels can ignore hints, and active LA57 can
produce addresses above 48 bits. Callers must preserve full pointers.
[Linux interfaces](KERNEL_API.md) · [gVisor exceptions](GVISOR.md)

## Compiler profiles and runtime diagnostics

| Option | Default | Effect |
| --- | --- | --- |
| CONFIG_CXX_ALLOCATOR | true | Replace global C++ new/delete. Typed hooks remain available separately. |
| CONFIG_NATIVE | true | Use the build CPU for Rust and C/C++. False selects the compiler baseline. |
| CONFIG_WERROR | true | Treat native compiler warnings as errors. |
| CONFIG_WARNINGS_ARE_ERRORS | false | Abort on runtime allocator warnings and override reference mismatch tolerance. |
| CONFIG_TOLERATE_REFCOUNT_TYPE_MISMATCH | false | Warn and complete eligible reference bookkeeping on identity mismatch. Entry-version errors remain fatal. |
| CONFIG_RUST_UB_CHECKS | false | Use the optimized UB, strict-init, const-check and debug-assertion test profile with private symbols. |
| CONFIG_POLLY | true | Enable Polly for native compilation and combined LTO. |
| CONFIG_BOUNDS_SAFETY | true | Probe and enable optional compiler bounds-safety flags where supported. Native bounds sanitization remains separately enabled. |

Mandatory target hardening follows custom Rust flags. The driver rejects
cross-DSO CFI. Type strictness is a process API choice rather than a compiler
setting. Native builds randomize private Rust layouts with a fresh 64-bit
seed recorded in `hardening.json`. Set `IRRALLOC_LAYOUT_SEED` to reproduce
it. Foreign ABI structs retain their asserted C layout.
[Build profiles](BUILD.md) · [Type checks](CONTRACT.md#match-type-and-entry-version)

[Defaults in the build script](../build.rs) · [Configuration invariants](../src/config.rs)
