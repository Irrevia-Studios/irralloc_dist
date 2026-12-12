# Small allocation placement and guarded sampling

Small allocations have three placement paths. The allocation route controls
which addresses can be reused, which limits apply and whether guard pages are
adjacent to the object.

| Placement | Selection | Reuse boundary |
| --- | --- | --- |
| Shared slab | Ordinary small allocation in the thread's arena | Only the original type/entry record can reuse a slab, even after purge. |
| Private slab | Known type selected before its first route | The record's own lazy small-class reservation. |
| Guarded sample | Eligible shared allocation, subject to the rate and available slots | A single page with two inaccessible neighbors. The same type/entry record may reuse it after reclamation and quarantine. |

Large and over-page-aligned allocations use independent mappings that can
eventually unmap. They have no permanent slab assignment. Privileged
retirement has a [separate permanent-address rule](RUNTIME_POLICY.md#privileged-allocation).

## Shared slabs

A slab divides pages into equal-sized slots. The owner is its full interned
type identity and entry version. Generic, typed-unknown and known records
occupy separate slabs. Per-type partial, cached-empty and protected-empty
lists use the arena's class locks, random streams and quarantine arrays.
Direct bin lookup stays within the record. Record/bin exhaustion returns
`ENOMEM` and preserves segregation.

The cost is at least one slab for each live type/arena/class combination.
Free and trim can purge eligible pages while retaining their virtual addresses.
Same-type stale-pointer reuse remains possible. The ordinary type pool and
class capacity are separate from the private-region limits.
[Allocation paths](ARCHITECTURE.md)

## Choose a private region

Call `__typed_alloc_v1_isolate_type(descriptor)` with a known identity before
the record's first allocation route. Successful selection and a repeated
identical call preserve errno. An unknown type returns `EINVAL`, ordinary
routing already selected gives `EBUSY`, and exhausted count or virtual
budget gives `ENOMEM`.

The default permits 16 selected identities with 2 MiB usable per created
class and 64 MiB of aggregate virtual capacity for reservations, guards,
domain records and class metadata. Classes reserve space lazily. Failure
keeps any existing selection and does not route through shared slabs.
Resize retains the original type choice. Addresses and selection persist
while free and trim can discard physical backing. Outside the published
private bounds a negative lookup can skip the registry lock. Addresses in
the bounds still require locked ownership validation.
[Private-region implementation](../src/isolation.rs) · [Build limits](CONFIGURATION.md)

## Read a guarded-sample result

A shared nonzero class fitting one 4096-byte page with alignment at most a
page is eligible. The class RNG selects attempts under the class lock.
The usual rate is 1/10000. Unsampled calls avoid the sampling mutex.
Selected private types use their slab route.

An eligible page is selected uniformly from unused slots and reusable slots
with the same permanent record. The object is placed at a randomly selected
page edge with the requested alignment. Alignment slack can separate it
from the guard. Size queries return the requested extent. Trailing class
padding follows the ordinary zeroing and bounds-assurance rules.

The default pool reserves 1.5 MiB of user and guard address space for 128
slots, with a 64-entry protected first-in, first-out queue. The reservation
is created on first successful sampling. Saturation and recoverable setup
failure fall back to the matching slab. Rate 0 disables ordinary sampling.
Rate 1 forces attempts. A zero queue length permits recommit as soon as
the protected slot is eligible. A positive length must be smaller than the
slot count.

Reference-held retirement keeps the page registered and accessible under
the default policy. At final reclamation the allocator finishes its checks,
then protects and purges the page. Required protection or purge failure
aborts. A later allocation for the same record can recommit the slot.
[Sampling implementation](../src/sampling.rs) · [References](REFERENCE_COUNTS.md)
