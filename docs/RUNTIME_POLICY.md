# Process policies for compiler integration

Select the policy that matches the instrumentation and lifetime contract of
the participating code. The public C ABI accepts explicit aliases, counted
allowances, one-time ownership choices and privileged allocation. The
allocator supplies the runtime operations. The compiler or caller supplies
the instrumentation, descriptors and synchronization. The
[Rust adapter](RUST.md) uses a shared routing identity without selecting these
options.

| Decision | Interface | Duration |
| --- | --- | --- |
| Accept a specific directed alias | `__typed_alloc_v1_allow_alias` | Permanent directed type pair. |
| Permit explicit free through opaque code | `irralloc_refcount_unsafe_allow` and `irralloc_refcount_unsafe_revoke` | Counted token for a single allocation generation. |
| Include original ownership in the count | `irralloc_set_compiler_managed` | Write-once, applies to new allocations. |
| Clear storage when the owner retires | `irralloc_set_zero_on_retire` | Write-once, incompatible with compiler-counted ownership. |
| Permanently retire addresses | `irralloc_enable_privileged` or `irralloc_enable_privileged_with_flags` | One-way activation for new allocations. |

Type-wide [access assurances](TRUSTED_ACCESS.md) belong to one immutable
type/entry record. Process-family [type-checking bits](CONTRACT.md#set-process-family-strictness)
use a separate shared policy.

## Explicit aliases

```c
int __typed_alloc_v1_allow_alias(const struct typed_alloc_descriptor_v1 *base,
                               const struct typed_alloc_descriptor_v1 *supplied,
                               int bidirectional);
```

Pass zero for base to supplied, or one for both directions atomically.
Registration is idempotent, permanent and open to later calls, including from
new shared libraries. Register each permitted pair. A to B and B to C alone
permit no A to C operation. Registration copies scalar identities. It returns
0 with errno preserved, -1/`EINVAL` for an invalid direction, or -1/`ENOMEM` for
metadata exhaustion.

Pairs relax identity checks for free, resize, references and applicable
checked queries. The original allocation retains its type record, entry
version, access assumptions and placement. Geometry and lifetime checks still
apply. Descriptors follow the ordinary validity and readability requirements.

## Scoped refcount bypass

```c
struct irralloc_refcount_unsafe_token token = irralloc_refcount_unsafe_allow(p);
opaque_uninstrumented_call(p);
irralloc_refcount_unsafe_revoke(token);
```

Each allow issues an independent token with a base and a never-repeated
serial. Keep and revoke every token on normal and exceptional exits. Allowed
interiors are within the live or retained logical extent. A zero-sized
allocation accepts its base. Large in-place resizing updates the tracked
extent, including for inactive permanent identities.

While a token remains active, **explicit free** can reclaim the storage with
references outstanding. This permission is allocation-wide across threads.
Type, version, canary, geometry and owner checks still apply. Internal
moving-resize retirement follows normal reference policy. The developer must
prevent payload accesses and stale reference operations after forced
reclamation.

Revocation uses the token without dereferencing payload and works after free
or unmap. A tracked duplicate or invalid token is fatal. Unmanaged input
returns the zero token, and an unknown revoke against unmanaged storage is
ignored. Metadata exhaustion returns the zero token and `ENOMEM`. Other
successful and no-op calls preserve errno. Normal nodes recycle. Privileged
large reservations can keep one inactive identity once all tokens are
revoked. Tokens never carry authority across address reuse. Fork inherits a
private snapshot, including allowances held by threads absent from the child.
[Registry implementation](../src/interop.rs)

## Destructive retirement

Select `irralloc_set_zero_on_retire(1)` to clear reference-held storage when
its owner retires. Independently page-sized storage becomes inaccessible and
is purged. Shared-page storage is zeroed and kept out of reuse until final
release, which checks for writes. Counts and addresses stay registered.
Outstanding references can retain address space and shared backing indefinitely.
Applications must stop using the payload at owner retirement. The mode
implements no memory-tag transition.

A zero freezes default retention. The setter takes 0 or 1, preserves errno on
success, and returns -1/`EINVAL` for invalid input or conflict with compiler
ownership and -1/`EALREADY` after selection. Fork inherits the private choice.
[Default retention and counted ownership](REFERENCE_COUNTS.md)

## Privileged allocation

`irralloc_enable_privileged(0)` forces eligible shared small allocations to
attempt guarded sampling. A full pool or recoverable setup failure falls back
silently to the matching slab. `irralloc_enable_privileged(1)` keeps the
ordinary sample rate. Both activate permanent address retirement for new
allocations. Existing objects keep their mode, although a slab can drain once
a privileged neighbor is reclaimed. New replacements follow current mode.

`irralloc_enable_privileged_with_flags` makes two independent selections in
the same activation. `IRRALLOC_PRIVILEGED_GUARD_OPT_OUT` (1) keeps the ordinary
sample rate. `IRRALLOC_PRIVILEGED_TRUSTED_OPT_OUT` (2) restores eligible
build-enabled direct-canary, write-after-free and padding checks. It leaves
uncounted lifetime and coverage typing in force. Unknown bits give
`EINVAL`. Repeated valid activation gives `EALREADY`. Success preserves errno.
`irralloc_privileged_flags()` returns the selected mask, or zero before
activation. [Diagnostic details](TRUSTED_ACCESS.md#privileged-selection)

On first privileged reclamation a slab leaves reusable lists and drains its
live objects, outstanding references and dead quarantine entries. Exclusive
full slot pages can be discarded early. The empty slab is protected and
purged. Samples retire permanently. Large mappings discard backing and keep
an inaccessible reservation. Address capacity is finite.

## Allocation failure and restart advice

Allocation failure still uses `ENOMEM`. `irralloc_last_allocation_failure()`
reports the thread's last allocation attempt as NONE (0), RESOURCE (1),
CAPACITY (2) or METADATA (3). APIs outside allocation have their own errors.
CAPACITY includes exhaustion of the configured private-region budget.
Required protection, ownership and corruption failures retain fatal behavior.

The status query writes seven `uint64_t` fields to an aligned writable
`irralloc_privileged_status` (56 bytes, alignment 8). NULL gives
-1/`EINVAL`. Its saturating concurrent counters are approximate.

| Fields | What they describe |
| --- | --- |
| `enabled`, `guard_opt_out` | Activation and sampling selection |
| `guard_attempts`, `guard_fallbacks` | Forced sampling attempts and fallback events |
| `allocated_bytes`, `retired_bytes` | Cumulative claimed or unusable virtual capacity, including sample/large guards and a draining slab's unusable remainder |
| `restart_recommended` | Sticky advice computed on status polls |

Advice requires at least five minutes of mode age, at least 75% of claimed
bytes retired, and pressure from a class at 75% of capacity or at least 16 TiB
of retired reservations. The material-waste minimum is the smaller of 1 GiB
and one eighth of the smallest pressured class's slab capacity. Class capacity
counts whole slabs. Guard slabs count toward the high-water mark. Once all
conditions hold, the observation window starts. A poll below the threshold
resets the window before the one-minute latch. Concurrent polls serialize
the snapshot and update of the observation window. These
counters describe virtual capacity, not resident memory. The daemon decides
whether and when to replace the process. [Status implementation](../src/runtime.rs)
