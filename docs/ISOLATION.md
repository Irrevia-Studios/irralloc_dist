# Permanent slab ownership, private regions and guarded samples

irralloc assigns small-object pages permanently to their recorded type and
allocation-interface version. This prevents one type from acquiring pages that
previously held a different record. Private regions add reserved address space
for selected types, and sampled allocations add inaccessible guard pages.

An arena groups independently locked size classes. A slab contains equal-sized
slots from one class. Quarantine is a bounded queue or random stage that delays
storage reuse after reclamation.

## Default type segregation

All small slab allocations are segregated by full interned type identity and
allocation entry version. Different known identities never share a slab;
generic and typed-unknown storage are separate from known types and from each
other. Sharing an arena does not weaken segregation. A slab's assignment
persists for process lifetime, including after free, quarantine and trim.
Physical pages may be purged and recommitted only for the same record.

Type-specific partial, cached-empty and protected-empty lists share existing
arena/class locks, RNGs and quarantine arrays. Direct record/class bin lookup
avoids scanning other types. Bin/record exhaustion returns ENOMEM without
mixed-type fallback. The private-region identity and budget limits below do
not limit the number of ordinary segregated types.

The cost includes at least one slab for each live type/arena/class combination.
Sparse types can incur physical-page fragmentation. Empty eligible pages can be purged without abandoning their
permanent virtual reservations. Same-type stale-pointer reuse remains possible.
Large/over-page-aligned mappings are independent but eventually unmap; their
addresses do not have this permanent slab assignment guarantee.

Known typed identities can select permanent private small-object regions before
their first allocation attempt. Shared small allocations can separately enter a
bounded guard-page sampling pool.

## Type selection

`__typed_alloc_v1_isolate_type(descriptor)` requires a known identity. Repeated
selection succeeds; a type whose ordinary routing is already chosen returns
EBUSY. Unknown identity returns EINVAL. Exhausted type count or address budget
returns ENOMEM. Successful selection preserves errno.

Selection applies to the full identity and entry version. Private class
reservations are lazy and retain the common slab ownership, reference, canary
and quarantine rules. Allocation failure does not silently use shared slabs.
Ordinary realloc retains selection. Large or over-page-aligned allocations
use independent large mappings rather than a private small-class region.

The defaults allow 16 identities, 2 MiB usable bytes per created class and a
64 MiB aggregate private address budget. The budget includes user reservations,
guards, domain records and class metadata. It is not 64 MiB of immediately
committed payload memory. Reservations and selection persist for process
lifetime; free and trim can release physical pages but do not remove selection.

Published private mapping bounds only grow. A negative ownership lookup can
skip the registry lock outside those bounds. Addresses within the bounds still
require locked registry validation.

## Guarded sampling

A shared nonzero small class that fits in one 4096-byte page, with alignment at
most a page, is eligible. Default selection probability is 1/10000 per eligible
allocation attempt. The owning class RNG selects it under the existing class
lock; an unsampled allocation does not take the sampling mutex.

A sample is placed at a random left/right page edge with the requested
alignment. Two inaccessible pages neighbor its data page. Size queries report the requested extent. Trailing class padding is
initialized to zero and checked according to the bounds-assurance policy.
Alignment slack beyond the slot can remain between the slot and a guard. Selection
is uniform among currently eligible pages, including never-used pages and reusable
pages permanently owned by the requested type/entry record.

The defaults provide 128 slots, a 64-entry protected first-in, first-out (FIFO) free queue and a 1.5 MiB
user/guard reservation created on first successful sampling. Saturation or
recoverable setup failure falls back to the matching type's slab path. Each
sampled page retains its first type/entry owner permanently and can only be
recommitted for that owner. Selected private types bypass sampling.

Retirement with references keeps the data page accessible and registered.
At final reclamation, ownership/type/size/canary checks precede required page
protection and purge. The page stays inaccessible until its slot is recommitted
for another allocation. Required protection or purge errors abort. Reuse does
not provide a permanent allocation-generation check.

Rate 0 disables sampling; rate 1 forces attempts while capacity is available.
FIFO length 0 permits immediate recommit after protecting freed pages. A
positive FIFO length must be smaller than the slot count so the queue alone
cannot retain every slot. Settings are in [CONFIGURATION.md](CONFIGURATION.md).
