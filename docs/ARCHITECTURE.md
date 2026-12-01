# Allocation paths and synchronization

irralloc groups threads' small allocations into arenas with independently
locked size classes. A slab is a region divided into equal-sized slots for one
class; its metadata records the type and allocation-interface version assigned
to it. This permanent assignment prevents other records from reusing its pages.

irralloc routes small allocations through per-arena slab classes, large
allocations through guarded mappings, and selected types through permanent
private small-object domains.

| Path | Storage and ownership |
| --- | --- |
| Common slab regions | 49 default classes through 128 KiB, or 37 through 16 KiB. Each slab has a permanent type/entry owner; per-type lists share class locks, random-number generators (RNGs) and quarantine infrastructure. |
| Isolated small types | Private lazy class reservations selected before the first allocation attempt. The same slab lifecycle applies. |
| Sampled small allocations | Bounded single-page slots with inaccessible neighbors and a protected free FIFO. |
| Large / over-aligned allocations | Independent guarded mappings recorded in a separate locked ownership table. |
| Ordinary zero-size objects | Freeable slots in inaccessible storage. Over-aligned zero-size requests can have positive capacity. |

Nonzero small requests include the configured eight-byte canary before class
selection. Aligned classes preserve power-of-two alignment through one page;
larger alignment uses the large path. Large sizes use four-per-doubling rounding
or page rounding, according to configuration.

Ordinary small allocations use the allocating thread's assigned arena, including
known typed records shared by many threads. Each arena retains permanent per-type
slab ownership; sharing an arena never allows different records to share a slab.
Explicit private domains retain their own selected classes. Thread sharding can
increase the number of live type/arena/class combinations and their cached pages;
`CONFIG_N_ARENA` bounds that space/concurrency tradeoff.
Each record holds compact direct arena indices; arena rows and size-class list
heads are created only when used. Existing-bin lookup needs no additional
global lock or hash-table search.
Private selection adds separate regions to permanent slab segregation. Mutable
allocation state is accessed under nonallocating, cache-line-aligned mutexes backed by Linux futex waits. Guards are
thread-bound and expose values only while holding the corresponding lock.

## Metadata

Allocator state, slab metadata, alternating large tables and the type pool occupy
a guarded reservation separate from user storage. Pages are committed on demand.
Descriptor/text records and type-specific slab list heads remain for process
lifetime. Type/entry ownership is stored once per slab, not in per-slot arrays,
and is never cleared by quarantine, trim or physical-page purge. Optional
reference arrays use four-byte entries and recycle after full slab release.
Detached reference arrays and recycled allowance nodes mask their next links
with the link storage address shifted right by 12. Null links are encoded too;
list heads and links in active allowance chains remain ordinary addresses.
Decoding precedes the existing full-extent/alignment checks and rejects direct
self-links before publishing the next head. This inexpensive positional XOR is
noncryptographic obfuscation: an address disclosure reveals the mask, and
range-valid corruption or longer cycles can remain possible. It adds no
authentication and does not change public allocation pointers.
The default pool cap is 32 GiB of reserved virtual space. Interning folds the
32-byte digest as four words into a noncryptographic bucket index; bucket
matches still require the complete identity, entry version, flags and layout.
Bucket collisions never share a type record or allocation placement. A published
ordinary/private domain choice is read with Acquire ordering; only the initial
zero selection races a compare-exchange against explicit isolation. Version and
identity validation share one checked immutable record within each operation.
Generic null-descriptor routing returns before entering the interning frame.

Final slab reclamation uses the cleared-retirement flag already read by the
same operation under the class lock. Lookup returns a consumed owner snapshot
carrying the reference state read under that lock. Free/reference updates reuse
it only within the same uninterrupted locked operation; moving resize reacquires
a fresh snapshot at completion. Attached-array bounds remain checked, and lookup
reuses its already validated slab metadata.

Explicit free revokes allowances once under the owning allocation lock; final
reference release and moving resize perform their own revocation before
reclamation. New allowance registration takes the same lock.

Dirty bits are tracked only when `CONFIG_ZERO_ON_ALLOC=true` and
`CONFIG_ZERO_ON_FREE=false`; other configurations do not consult them.

Each class caches its fixed region/slab capacity, scaled random/FIFO quarantine
lengths and permanent type-bin row at initialization. Compiled array extents
bound the cached lengths; slot/address validation and current committed-metadata
and address-overflow checks remain on access.
Class selection considers a bounded window of partial, cached or protected
slabs. Each per-type partial list maintains its length under the class lock.
Selection draws a uniform offset within the live window, then traverses only
through that offset. Checked count updates and per-node metadata bounds remain
required. Unused-slab selection admits at most the configured window of eligible
slabs and scans at most the reuse delay plus that window, allowing selection
past a recently freed prefix. Fresh placement inserts randomized inaccessible
slabs, with a maximum usable run set by `CONFIG_GUARD_SLABS_INTERVAL`.
Quarantine and empty-slab ages count operations in the owning class.

Large ownership uses power-of-two open-addressed tables. Lookup rejects empty
and deleted sentinels. Rehash commits an alternate table before publishing it
and revokes the old table under the same lock. Table capacity is bounded by the
configured class-region backing size and compiled Region stride. Internal Rust
layouts are randomized per build; explicit alignment, zero-valid mapping fields
and size_of/align_of geometry remain required. Fixtures read compiled policy
offsets from private ELF metadata rather than C declaration order.

The uncontended mutex path excludes the spinning/waiting frame. The futex mutex
tries a bounded spin for a short uncontended-state holder before
entering the wait protocol. Observing existing waiters enters that protocol
immediately. Successful acquisition retains Acquire ordering, unlocking retains
Release ordering, and the contended state still triggers a wake.

## Randomness

Linux getrandom supplies 40-byte seed material. Software ChaCha8 produces a
1024-byte cache and reseeds after 256 KiB. Derived streams consume distinct parent
material. Native-word uniform sampling uses a full-width multiply and rejection
step. Persistent mmap state stores primitive arrays and scalars, avoiding an
assumed upstream RNG layout. Temporary seeds, RNG objects and replaced caches
use zeroize.

## Initialization and fork

An early constructor creates the sealed shared type-policy mappings. Allocator
state is early or lazy according to `CONFIG_SELF_INIT`. During registration of
atfork handlers, initializer-local native thread-local storage (TLS) permits synchronous libc allocation
without exposing partially built state to other threads. Bootstrap gates use
process IDs so a child can recover unpublished private initialization state.

Fork holds the initialization gate, closes and drains sharded moving-resize
admission, then locks policy configuration, domains, samples, large ownership,
isolated/shared classes, unsafe-token registry and the type pool. The parent releases those gates and
reopens admission. The child resets private locks and admission counters,
reseeds allocation RNGs and retains the shared policy choice. User allocations
and counted references follow the forked address-space copy.

## Native boundary

The no_std GlobalAlloc adapter uses one process routing identity and preserves
over-alignment through allocate/copy/free when resizing. It does not embed the
core in Rust applications. [RUST.md](RUST.md) covers startup integration.

C adapters expose the standard symbol families and initial-exec TLS helpers.
C++ adapters implement allocation exceptions, new_handler retry and delete
variants. The Rust allocator does not unwind. One private C++ callback wrapper
exempts the application new_handler from closed-unit indirect-call CFI; other
native checks remain active.

Combined Rust/C/C++ LTO and protection limits are detailed in
[HARDENING.md](HARDENING.md). [UNSAFE.md](UNSAFE.md) identifies the conditions on
mapping and foreign-pointer operations.

## Optional process policy

runtime.rs holds irreversible new-allocation policy and approximate waste/guard
counters. references.rs records compiler ownership and destructive-retirement
state inline in the count word. interop.rs indexes counted unsafe allowances by
serial and allocation generation in the existing bounded metadata pool; owner
locks precede registry and pool locks. Aliases use immutable directed pair nodes
under the type-pool lock. No new external dependencies or global heap allocations
are introduced. Full semantics are in [RUNTIME_POLICY.md](RUNTIME_POLICY.md).
