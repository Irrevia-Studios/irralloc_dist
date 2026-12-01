# Mapping and foreign-pointer boundaries

irralloc uses unsafe Rust where operating-system mappings and foreign pointers
cannot be expressed entirely through safe references. The boundary must establish
the extent, alignment, validity, lifetime, aliasing and synchronization needed by
each access. Foreign-function interface (FFI) callers retain their language and
application binary interface (ABI) obligations.

Owned Rust denies implicit unsafe operations inside unsafe functions. Necessary
unsafe blocks carry local conditions for extent, alignment, lifetime, aliasing
and synchronization.

| Source | Conditions before unsafe access |
| --- | --- |
| `src/lib.rs`, test-only `src/version_fixture.rs` | Foreign storage follows its ABI contract. Allocation locks validate bases, state, canaries and type/version. Moving copies have checked nonoverlapping extents and pinned owners. |
| `src/slab.rs` | Class mutex holds metadata and payload transitions. Metadata indices fit committed bytes; slots and quarantine links are bounded. Per-slot allocation nonces occupy aligned protected entries disjoint from the slab header and padding pairs; reuse validates the previous inactive value before replacing its nonce and cached state. Final release installs the inactive tag only after retained payload use ends and accessible backing is established. Adjacent reads stay inside the same live slab's occupied, uncleared slots and touch only reserved canary bytes; unused/protected retirement is skipped. Per-type list heads validate their immutable class owner. Slab type assignment never changes; reference arrays detach only after whole-slab release. |
| `src/large.rs` | Region mutex stabilizes the power-of-two ownership table. Alternate backing is committed before rehash. Guard/mapping arithmetic is checked; moving realloc copies into an independently owned replacement before retiring the source. Fixed-address remapping is not used. |
| `src/types.rs` | Foreign descriptors are copied with unaligned reads. Text is bounded through NUL. Pool ranges, alignment and record markers validate handles. Atomic bin publication follows initialization under the unique type/class lock; list mutations require that lock. Records and bins are permanent; reference arrays need detached ownership to recycle. |
| `src/interop.rs` | Owner then registry then pool locks; bounded checked intrusive chains; monotonic nonzero serials; detach before node reuse; at most one inactive permanent-mapping identity. Detached free links decode and pass full Node range/alignment checks before publishing a new head. |
| `src/isolation.rs` | Domain mutex protects registered permanent addresses and lazy publication. Created classes have their own locks. |
| `src/sampling.rs` | Sampling mutex covers membership, live state and bounded page/FIFO indices. Final release precedes protection and purge. |
| `src/os.rs` | Linux LP64 signatures, native-width variadic operands and valid mapping geometry. Foreign address arithmetic does not prove readable/writable storage. |
| `src/futex.rs` | Borrowed live aligned AtomicU32 covers the syscall; no payload is exposed and errno is restored. |
| `src/lock.rs`, `src/bootstrap.rs` | Acquire/Release ownership, thread-bound guards and explicit fork/init ownership for raw access or reset. |
| `src/state.rs`, `src/free_policy.rs` | Exclusive initialization or fork gates cover zero-valid mappings. Publication is ordered; the permanent choice uses a non-executable sealed file and a writer alias restricted to the original process. |
| `src/stats.rs` | Valid writable FILE; bounded snapshots release allocator locks and metadata access before fwrite. The native caller disables cancellation until Rust returns; callbacks must preserve that state and return normally. |
| `rust/irralloc-allocator/src/lib.rs` | GlobalAlloc supplies nonzero valid layouts and live exclusive bases. Aligned replacement is allocated before an exact minimum-extent nonoverlapping copy; the original is freed only after success. Zeroing covers fresh requested bytes. |
| `native/abi.c`, `native/new.cpp` | Header/FFI layout agreement, native-width sizes, startup TLS and C++ exception confinement. FILE formatting restores cancellation only after Rust returns. Only the documented new_handler boundary exempts indirect-call CFI. |

Compiler-assurance state, canary derivation, RNG, reciprocal division, geometry, zero scanning, reference state and runtime
policy modules forbid unsafe code. The compiler wrapper also forbids it in active chacha20,
strength_reduce, rand_core and cfg-if, overriding dependency lint caps and
force-warn switches. Upstream zeroize retains its volatile-erasure internals.
Retained sibling sources are outside the active dependency graph.

A foreign caller still supplies live readable descriptors/text and live writable
outputs with required extent/alignment. FILE objects and application payload
synchronization follow their own ABI/language rules. A checked address range
cannot establish these properties for arbitrary memory.

Reference acquisition requires an owner or existing counted reference. Owner
operations and final reclamation are serialized; read-only queries permit held
retirement under their pointer contracts. References do not extend C++ object
lifetime or authorize arbitrary stale-pointer access.

Slab reclamation's cleared-state snapshot comes from the same locked operation
that retires the owner or releases the final reference. It never crosses a lock
release or replaces ownership, canary or protection validation.
Unused-slab traversal is capped by the configured reuse delay plus selection
window; every visited link still passes committed-metadata bounds checks.
Partial-list length and links change under the same class lock. Selection uses
that length only to choose a bounded offset; every traversed or selected node
still passes metadata bounds. The fixed class capacity is cached from initialized
geometry; committed-byte and address-overflow checks remain on metadata access.

Slab owner lookups return a non-Copy snapshot of the object and reference state.
Free consumes it before any ownership/reference or slot-resize-state change,
under the same uninterrupted class lock. Resize completion performs a fresh
lookup after reacquiring the lock. No snapshot supplies authority across an
unlock. Lookup reuses its checked slab metadata while reference arrays retain
their complete pool and slot bounds. Allowance-registration paths acquire the
allocation lock before the registry lock, so explicit-free revocation remains
current until that operation completes; other reclamation callers revoke their
allocation's permissions themselves.

Kernel page checks complement, but do not establish, Rust/foreign-pointer
aliasing and lifetime contracts.

Unpublished policy-writer recovery never unmaps an inherited writer address:
DONTFORK may have removed that mapping, allowing another child mapping to own
the hole. A fork before exclusion can instead retain the three inaccessible
pages from that abandoned initialization.
