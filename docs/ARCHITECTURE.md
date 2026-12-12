# Allocation paths and synchronization

irralloc chooses storage by size, alignment, type/entry identity and process
policy. Arena locks serialize small-object bookkeeping. Independent locks cover
guarded samples and large mappings.

| Path | Placement and capacity |
| --- | --- |
| Shared slabs | Four arenas by default. Each arena supports 49 classes through 128 KiB or 37 through 16 KiB with extended classes disabled. Each slab owns a single type/entry record for life. |
| Private slabs | Selected known types get lazy private class reservations. The same slab, ownership and reference rules apply. |
| Guarded samples | Eligible shared requests enter a bounded one-page pool with inaccessible neighbors and a protected free queue. |
| Large and over-aligned requests | Independent guarded mappings with a separate ownership table. Large sizes use four-per-doubling rounding or page rounding. |
| Ordinary zero-size requests | Freeable slots in inaccessible storage. Over-aligned zero-size calls can have positive capacity. |

Nonzero small requests include the configured eight-byte canary in class
selection. Alignments through a page can use aligned classes. Larger alignments
use the large path. Threads use their assigned arena for ordinary typed and
generic traffic. Multiple arenas can reduce lock contention and increase the
number of live type/arena/class combinations. Existing type/class bins use
direct indices and need no global-table lookup. [Geometry and bounds](CONFIGURATION.md) ·
[Placement guarantees](ISOLATION.md)

## What survives reuse

The allocator keeps state, slab metadata, alternating large tables and the type
pool in a guarded reservation separate from user storage. It commits pages on
demand. Descriptor text, type records and type-specific list heads remain for
process lifetime. Slab ownership is recorded once per slab and survives purge
and recommit. Four-byte optional reference entries live in arrays that can
recycle after whole-slab release.

Type interning folds the 32-byte digest to select a bucket, then checks the
entire identity, entry version, flags and layout. Bucket collisions still
produce separate records. The default guarded type pool reserves 32 GiB.
Null-descriptor generic calls bypass interning. A record's ordinary/private
routing choice is published atomically and read with Acquire ordering.

Detached reference-array and allowance free-list links use positional XOR
with the storage address shifted right by 12. Decoding precedes range,
alignment and self-link validation. The mask is recoverable from the address,
and range-valid corruption can evade these checks. User pointers are unchanged.

## What the locks protect

- Slab classes own their list lengths, slot state, reference arrays,
  random streams and quarantine operations. The selection window is bounded.
  Partial-list choice draws an offset within that window; fresh selection
  inserts inaccessible slab ranges. Unused-slab scanning is bounded by
  the reuse delay plus selection window.
- A slab operation consumes its checked owner and reference snapshot under the
  same lock. Moving resize reacquires the lock and rechecks the source before
  completion. Allowance registration uses the owner lock. Explicit free,
  final release and moving resize revoke the applicable allowances before
  reclaiming storage.
- Large mappings use power-of-two open-addressed tables. Rehash commits an
  alternate table before switching to it under the large lock. Geometry uses the
  compiled stride and alignment, which can vary with Rust layout randomization.
- Cache-line-aligned mutexes use Acquire/Release handoff. An uncontended
  acquisition avoids the waiting frame. The contended path spins within a bound
  before entering Linux futex waits and wakes a waiter on contended release.

Class metadata caches fixed geometry, quarantine lengths and permanent bin
indices. Each metadata access still checks current committed bounds. Dirty bits
are consulted only when zero-on-allocation is enabled and zero-on-free is off.
Reuse and empty-slab delay are counted in class operations.
[Unsafe access requirements](UNSAFE.md) · [References and retirement](REFERENCE_COUNTS.md)

## Initialization, randomness and fork

The early constructor establishes shared policy. `CONFIG_SELF_INIT` selects
early or lazy allocator-state creation. During atfork registration, native
thread-local storage permits synchronous libc allocation by the initializer.
Other threads wait for publication. A child can recover unpublished private
initialization based on the process ID.

Linux `getrandom` supplies 40 seed bytes. Software ChaCha8 fills a 1024-byte
cache and reseeds after 256 KiB of output. Derived streams consume separate
parent material. Uniform sampling uses a full-width multiply and rejection.
Persistent state stores primitive arrays and scalars; temporary seeds, RNGs and
replaced caches are erased through zeroize.

Fork closes and drains moving-resize admission, then locks shared policy,
domains, samples, large ownership, isolated/shared classes, the allowance
registry and the type pool in order. The parent releases the locks and reopens
admission. The child resets private locks and counters, reseeds allocation RNGs
and retains the shared policy choice. Allocations and reference counts follow
the address-space copy. [Process policy](RUNTIME_POLICY.md) · [Linux interfaces](KERNEL_API.md)

## Native boundaries

The C adapter exports standard allocation interfaces and thread-local helpers.
The C++ adapter handles allocation exceptions, `new_handler` retry and delete
variants. One private wrapper exempts the application-supplied `new_handler`
call from closed-unit indirect-call checks. The Rust core aborts on panic.

The Rust global-allocator adapter uses one process routing identity. For an
over-aligned resize it allocates, copies and frees under the existing typed
interfaces. Both adapters use the same startup-linked library.
[Native and compiler protections](HARDENING.md) · [Rust integration](RUST.md)

`src/runtime.rs` publishes irreversible new-allocation policy. `src/references.rs`
packs ownership and destructive retirement into the reference word.
`src/interop.rs` tracks generation-bound allowances in the bounded type pool.
Directed alias registration also uses permanent type-pool records.
[Public contracts](CONTRACT.md)
