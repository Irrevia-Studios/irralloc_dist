# Unsafe operation boundaries

Read the conditions at the call site before using a Rust unsafe block or
calling an allocator FFI entry. Numeric bounds and page permissions cover
address geometry. Pointer validity, lifetime, aliasing and synchronization
have additional caller and locking contracts. Owned Rust denies implicit
unsafe operations in unsafe functions.

| Code | Conditions established before access |
| --- | --- |
| `src/lib.rs` and version fixtures | Caller provides live foreign storage where required. The owner lock stabilizes base, allocation state, type/version and tags. A moving copy pins the source and checks both nonoverlapping extents. |
| `src/slab.rs` | The class lock owns slot and metadata transitions. Slab and slot indices fit committed backing, nonce/padding records are disjoint, and list heads belong to the immutable class owner. Adjacent reads reach only reserved canary bytes on occupied, accessible neighbors. Relink checks include committed bounds. |
| `src/large.rs` | The region mutex stabilizes the ownership table. Checked guard and mapping geometry precedes access. Alternate backing exists before rehash, and moving resize owns both allocations during the copy. |
| `src/types.rs` | Foreign descriptors are copied with unaligned reads and canonical text is bounded through NUL. Record markers, alignment and pool extents validate handles. Bin publication follows initialization under the unique type/class lock. Reference arrays detach before recycling. |
| `src/interop.rs` | Take owner, registry and pool locks in order. Check full node extents, alignment and detached decoded links. Serial identity does not transfer across reuse. At most one inactive identity remains per permanently tracked mapping. |
| `src/isolation.rs` and `src/sampling.rs` | The domain mutex protects permanent bounds and lazy publication. Created classes get their own locks. The sampling mutex protects membership, live state and bounded FIFO/page indices. Final release precedes purge or protection. |
| `src/os.rs` and `src/futex.rs` | Use Linux LP64 call layouts, native-width syscall operands and checked mapping geometry. A futex borrows a live aligned `AtomicU32` and preserves errno. |
| `src/lock.rs`, `src/bootstrap.rs`, `src/state.rs` and `src/free_policy.rs` | Publication and raw initialization require initialization or fork ownership. Guards are thread-bound and synchronize through Acquire/Release. Mapped zeroed state must be valid. Policy writers are excluded from fork. |
| `src/stats.rs` and `native/abi.c` | Use valid writable FILE storage. Bounded snapshots release allocator access before callbacks. The native adapter holds the stream lock across the record and restores cancellation only after unlocking. Callbacks return normally. |
| `native/new.cpp` | Preserve the header/FFI layout, startup TLS and C++ exception boundary. Limit the callback instrumentation exemption to the documented `new_handler` call. |
| `rust/irralloc-allocator/src/lib.rs` | GlobalAlloc supplies nonzero valid layouts and live exclusive bases. Aligned replacement is allocated before a checked minimum-extent copy, and the source is freed after success. |

## Keep snapshots under their owning lock

Slab lookup returns a noncopyable owner and reference snapshot. Free or
final release consumes it under the same lock, including its
cleared-retirement state. Moving resize validates afresh when it reacquires
that lock. A snapshot supplies no authority across an unlock. Reference
array checks retain their pool and slot bounds. Explicit free revokes
allowances under the owner lock and registry mutations use the same ordering.

Partial-list lengths and link changes share a class lock. Selection uses a
bounded offset and validates the nodes it visits. Unused-slab traversal
has a bound of reuse delay plus selection window. Cached class geometry
does not replace checks of committed backing or address overflow.

Fork recovery of an unpublished policy writer leaves its historical address
alone. `DONTFORK` may already have removed the old mapping, and another
child mapping can own that address. Fork before exclusion can retain three
inaccessible pages from abandoned initialization.
[Allocation synchronization](ARCHITECTURE.md) · [Linux mappings](KERNEL_API.md)

## Keep caller obligations at the boundary

Supply live readable descriptor/text storage, aligned writable outputs and
valid FILE objects for their documented lifetimes. Acquire a reference while
already owning the allocation or holding a reference. A size query may
inspect retained storage only within its pointer contract.
[Public allocation contracts](CONTRACT.md) · [Reference rules](REFERENCE_COUNTS.md)

Assurance selection, canary derivation, randomness, reference state,
runtime policy, reciprocal division, geometry and zero scans forbid unsafe
code in their owned modules. The compiler wrapper also enforces this in
selected active dependencies. Upstream zeroize retains its volatile erasure
internals. [Dependency policies](DEPENDENCIES.md)
