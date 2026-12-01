# Build configuration

An irralloc build fixes its allocation geometry and protection options in the
shared library. An arena groups independently locked size classes; a class
contains slabs divided into equal-sized allocation slots. Metadata records
ownership and lifetime outside the user payload. Guard regions reserve
inaccessible addresses around selected storage.

`build.py` accepts `CONFIG_*` environment variables for geometry, reclamation,
protection and compiler controls. Booleans are exactly `true` or `false`;
numbers are unsigned decimal bytes or counts. The canary backend is a named
choice. Unknown options are rejected.
Verification restores the completed build's recorded options.

Per-slot protected metadata records the current and retained padding lengths in
four bytes. Canaried nonzero classes also retain an eight-byte allocation nonce
per slot, outside the payload. Zero-capacity and canary-disabled classes omit
this array. Metadata strides include only the slots in that class. Sampled pages
and large mappings record their requested extents separately from capacity.
Padding is zero-initialized and checked independently of canary and zeroing build
options. An explicit compiler bounds assurance can skip the scan; privileged
TRUSTED_OPT_OUT restores it. Hardware tagging alone provides no exemption.

## Geometry and storage

| Option | Default | Bounds and behavior |
| --- | --- | --- |
| CONFIG_N_ARENA | 4 | 1–256 arenas. |
| CONFIG_CLASS_REGION_SIZE | 34359738368 | Page-aligned usable bytes per class per arena, 32 MiB–1 TiB. Each class reserves twice this extent. |
| CONFIG_EXTENDED_SIZE_CLASSES | true | 49 classes through 128 KiB; false gives 37 through 16 KiB. Nonzero small requests include canary bytes. |
| CONFIG_LARGE_SIZE_CLASSES | true | Four-per-doubling rounding for large allocations; false rounds to pages. |
| CONFIG_TYPE_METADATA_REGION_SIZE | 34359738368 | Page-aligned 4 KiB–32 GiB pool cap for permanent records and recyclable slot arrays. |
| CONFIG_ISOLATED_TYPES_MAX | 16 | 0–256 permanently selected identities; zero disables new selection. |
| CONFIG_ISOLATED_REGION_SIZE | 2097152 | Page-aligned private usable extent per lazy class, 128 KiB–1 GiB. |
| CONFIG_ISOLATED_VA_BUDGET | 67108864 | Global private reservation/guard/metadata budget, 0–1 TiB; zero disables new selection. |

The default type cap is 32 GiB, or `1 << 35`, of guarded virtual space with demand
commitment. Descriptor/text records and lazy type/class list heads are permanent.
Slabs retain a single type/entry owner. Detached reference arrays can recycle
only after full slab release. Exhausted record/list-head storage returns ENOMEM;
exhausted reference-array storage aborts an explicit increment or decrement.
Slab count arrays are lazy in manual, compiler and privileged modes; a stored
per-slot ownership-model bit preserves the initial baseline until first API use.

The default shared slab reservation alone is 12.25 TiB of virtual address space.
It does not immediately commit that amount of physical memory. The compile-time
budget includes shared regions, allocator metadata, guards, isolation, sampling
and policy mappings and must fit below 128 TiB. Valid individual options can
still exceed that aggregate limit. Available contiguous holes, process limits
and application mappings remain runtime constraints.

Large table backing scales with class-region size and has a bounded live-object
capacity. High quarantine settings can create substantial metadata and physical
memory demand.

## Slab reclamation

| Option | Default | Bounds and behavior |
| --- | --- | --- |
| CONFIG_ZERO_ON_FREE | true | Clears usable slab bytes at final reclamation. |
| CONFIG_ZERO_ON_ALLOC | false | Dangerous expert option: when ZERO_ON_FREE is false, clears reused dirty slab storage before returning it. Fresh OS-zeroed storage is not rewritten. No extra effect when ZERO_ON_FREE is true. |
| CONFIG_WRITE_AFTER_FREE_CHECK | true | Checks those bytes on slab reuse; requires ZERO_ON_FREE. |
| CONFIG_SLAB_CANARY | true | Eight trailing bytes; active and inactive values both start with zero. |
| CONFIG_CANARY_BACKEND | siphash | Exactly siphash, chacha or xor; fixed at build time. XOR has weaker linear protection; see CANARIES.md. |
| CONFIG_CANARY_CACHE | true | Bounded class cache for shared slot sizes through 512 bytes. Private domains and larger classes derive directly; see CANARIES.md. |
| CONFIG_ADJACENT_CANARY_ALWAYS | false | Check both eligible adjacent canaries on every owner/final-reference release, overriding the sampling rate. Privileged mode forces checking independently. |
| CONFIG_ADJACENT_CANARY_SAMPLE_RATE | 10000 | Otherwise check on one uniformly selected release in N; 1 checks every release and 0 disables ordinary sampling. Privileged mode overrides zero too. |
| CONFIG_TRUSTED_CANARY_SAMPLE_RATE | 10000 | Direct active-canary checks for complete access claims and WAF zero-scans for lifetime plus coverage run with probability 1/N. Range 1–1000000; 1 always checks and zero is rejected. The privileged TRUSTED_OPT_OUT flag forces eligible build-enabled checks. Adjacent/inactive checks and erasure are independent. |
| CONFIG_SLOT_RANDOMIZE | true | Uniform choice among unused slots in the selected slab. A direct random hit avoids a bitmap rank search; false chooses the first unused slot. |
| CONFIG_SLAB_QUARANTINE_RANDOM_LENGTH | 1 | Scaled random stage multiplier; zero or power of two through 65536. |
| CONFIG_SLAB_QUARANTINE_QUEUE_LENGTH | 1 | Scaled FIFO multiplier; same bounds; zero bypasses the stage. |
| CONFIG_SLAB_QUARANTINE_MIN_LENGTH | 16 | Minimum enabled FIFO count; zero or power of two through 65536. |
| CONFIG_FREE_SLABS_MIN_REUSE_DELAY | 16 | Minimum empty-slab class-operation age, 0–65536. |
| CONFIG_FREE_SLABS_QUARANTINE_RANDOM_LENGTH | 32 | Random protected-empty-slab stage, 0–65536. |
| CONFIG_SLAB_SELECTION_WINDOW | 8 | Candidate scan window, 1–64. |
| CONFIG_GUARD_SLABS_INTERVAL | 1 | Maximum fresh usable run between inaccessible slabs; at least 1. |

Slot stage length is multiplier × `2^(maximum class shift − floor(log2(class
size)))`. Enabled FIFO length is the larger of its scaled length and configured
minimum. Its delay counts later reclamations in that class. Empty-slab age
counts class allocation/reclamation operations. These are operation counts,
not elapsed-time retention promises.

Private classes cap slot and protected-empty-slab quarantine together. Starting
with the minimum usable capacity after guards, they reserve one slot beyond
these stages, then give the random slot stage, slot FIFO and protected-empty
random stage their configured lengths in that order as capacity permits.
The empty-slab reuse delay still applies. Its age is measured modulo 2^64
class operations, so a slab retained for a full counter period can appear young
again until the delay elapses.

Candidate selection is uniform within the bounded eligible window. Fresh usable
runs vary from 1 through the guard interval; interval 1 puts an inaccessible
slab after every fresh usable slab. Disabling the random empty-slab stage leaves
the protected empty-slab FIFO available.

Default reference retention preserves usable contents until final release.
Explicit zero-on-retire and unsafe allowances change that policy; privileged
allocations permanently retire addresses. See [RUNTIME_POLICY.md](RUNTIME_POLICY.md).

Changing the zeroing policy is dangerous and intended for expert deployments,
including environments with hardware tag checking whose operators understand
the tradeoffs. Disabling both zeroing options exposes previous payload bytes on
reuse. Hardware tagging alone does not erase secrets. calloc always returns
zeroed requested bytes independently of these options.

## Large mappings and sampling

| Option | Default | Bounds and behavior |
| --- | --- | --- |
| CONFIG_GUARD_SIZE_DIVISOR | 2 | At least 1; controls randomized large guard extent. |
| CONFIG_REGION_QUARANTINE_RANDOM_LENGTH | 256 | Random delayed-unmap stage, 0–65536. |
| CONFIG_REGION_QUARANTINE_QUEUE_LENGTH | 1024 | FIFO delayed-unmap stage, any count 0–65536. |
| CONFIG_REGION_QUARANTINE_SKIP_THRESHOLD | 33554432 | Mapping sizes at least this threshold bypass mapping quarantine. |
| CONFIG_GUARDED_SAMPLE_RATE | 10000 | Eligible shared allocation probability 1/N; 0 disables, 1 forces attempts. |
| CONFIG_GUARDED_SLOTS | 128 | Sampled page count, 0–65536. |
| CONFIG_GUARDED_QUARANTINE_LENGTH | 64 | Protected sample FIFO. Zero is permitted. A positive length must be smaller than the slot count. |

Sampling saturation or recoverable setup failure falls back to shared slabs.
Details are in [ISOLATION.md](ISOLATION.md).

## Runtime protection and initialization

| Option | Default | Behavior |
| --- | --- | --- |
| CONFIG_SELF_INIT | true | Early allocator-state constructor; false leaves allocator state lazy. Shared policy is always established early. |
| CONFIG_SEAL_METADATA | true | Opportunistic MPK protection, with silent ordinary mprotect fallback. |
| CONFIG_ENFORCE_METADATA | false | Requires MPK key/protection success, even when SEAL_METADATA is false. |
| CONFIG_GVISOR_COMPAT | true | Allows only the detected gVisor exceptions and diagnostics in [GVISOR.md](GVISOR.md); requires its official proc marker. False retains the ordinary Linux requirements everywhere. |
| CONFIG_KERNEL_GUARDS | true | Optional bounded kernel guard advice on permanent inaccessible ranges. |
| CONFIG_LABEL_MEMORY | false | Requests mapping names; unsupported naming emits one warning. |
| CONFIG_STATS | false | Enables counters, mallinfo2 fields and malloc_info output. malloc_info snapshots one arena at a time with bounded stack space and releases metadata guards before FILE callbacks. mallinfo remains zero. |

Memory protection keys (MPK) restrict metadata access on supporting systems.
MPK fallback retains ordinary mprotect error handling: ENOMEM can be recoverable
when establishing new storage; required protection and other errors are fatal.
Enforce mode has no mprotect fallback. Access-control errors on an established
key are fatal. Both metadata options false disable MPK attempts.

Kernel guard advice covers whole ranges through 64 KiB and only boundary pages
for larger ranges. Unsupported advice leaves PROT_NONE protection intact. User
and held retired pages are excluded.

Reservations use randomized non-fixed hints above the four-level address range,
with NULL retry on a hinted-call error. Kernels may ignore hints and return low
addresses. LA57 hosts can return pointers above 48 bits; callers must retain
complete pointers. No fixed-address placement or CPUID-only assumption is used.

On ordinary Linux, the shared policy needs non-executable sealed memfd support
regardless of these MPK options. The [detected-runtime exceptions](GVISOR.md)
have a weaker cooperative policy-isolation contract. The two guarded aliases
reserve 24 KiB; only the 12 KiB read alias is inherited by children.

## Build controls

| Option | Default | Behavior |
| --- | --- | --- |
| CONFIG_CXX_ALLOCATOR | true | Global C++ new/delete replacements; typed C++ hooks stay available either way. |
| CONFIG_NATIVE | true | Build-CPU targeting in Rust and native code; false selects the compiler baseline. |
| CONFIG_WERROR | true | Native warnings as errors. |
| CONFIG_WARNINGS_ARE_ERRORS | false | Runtime allocator warnings abort; overrides reference mismatch tolerance. Distinct from native compiler WERROR. |
| CONFIG_TOLERATE_REFCOUNT_TYPE_MISMATCH | false | Warn and continue reference bookkeeping on identity mismatches, unless WARNINGS_ARE_ERRORS is true. Entry versions remain fatal. |
| CONFIG_RUST_UB_CHECKS | false | Test-only Rust UB/strict-init/const checks and debug assertions at optimization level 3; retains private symbols. |
| CONFIG_POLLY | true | Polly in native compilation and combined LTO; false supports controlled comparison. |

Custom Rust flags are accepted, then mandatory target hardening and the selected
UB setting are appended. Cross-DSO CFI flags are rejected. Type compatibility
policy is selected through the process API, not a build preset. See
[BUILD.md](BUILD.md) and [CONTRACT.md](CONTRACT.md).

Internal allocation tables, metadata records, RNG/state, slab/list/class and lock
structs use Rust representation, except the optional canary cache's fixed array layout. Cache-line and protected-page alignments remain
explicit. Private build metadata supplies policy offsets to native fixtures. Each native build enables
-Zrandomize-layout with a fresh 64-bit seed recorded in hardening.json. Set
IRRALLOC_LAYOUT_SEED to reproduce that layout. This is compile-time diversity,
not per-process randomization or a substitute for bounds checking. Foreign ABI
structures retain their asserted C layouts.
