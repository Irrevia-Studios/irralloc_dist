# Compiler access assurances

Register an access assurance only when the compiler or caller can support it
for every allocation of one exact known type/entry record. Registration
changes allocator behavior for that record. The allocator stores the claim
without proving or authenticating it. No proof-producing compiler is supplied.

| Bit | Claim the caller makes | Allocator consequence |
| --- | --- | --- |
| `TYPED_ALLOC_ACCESS_BOUNDS` (1) | Accesses fit the logical extent, including after resize. Offsets and lengths have been checked. | Omits padding scans unless privileged diagnostic override is active. |
| `TYPED_ALLOC_ACCESS_LIFETIME` (2) | Analysis covers every reference, alias, escape, transfer and release. Access ends by release, and the caller emits no allocator reference operations. | Uses uncounted ownership. Reference and unsafe allowance calls are rejected. |
| `TYPED_ALLOC_ACCESS_USAGE_COVERAGE` (4) | Every access and escape is accounted for. All allocation-management calls use known typed descriptors, including at foreign boundaries. | Requires known typed operations and queries. Unsafe allowance registration is rejected. |

The bits are independent. NONE is zero and ALL is 7. A known identity
may have a zero digest. The claims leave alignment, foreign-pointer validity,
payload synchronization, C++ object lifetime and confidentiality to their
existing contracts. The Rust global-allocator adapter registers no automatic
assurances.

## Register before routing

```c
int __typed_alloc_v1_register_access_assurances(
    const struct typed_alloc_descriptor_v1 *descriptor, uint32_t mask);
```

Supply a live readable descriptor and text for a known v1 identity.
Registration and its first allocation route compete on one atomic record.
The choice remains fixed even after all its allocations are freed.

| Record state or input | Result |
| --- | --- |
| First valid selection before routing | 0, preserves errno |
| Same selected mask, before or after use | 0, preserves errno |
| Attempt to change a selected mask | -1/`EALREADY` |
| First routing occurred without selection | -1/`EBUSY` |
| Unknown identity or unsupported bits | -1/`EINVAL` |
| Permanent record storage is exhausted | -1/`ENOMEM` |

A selected zero is immutable. Private-region selection is independent.
Realloc preserves the original type/entry record and a failed replacement
retains the old owner. Directed aliases permit specific operations without
transferring claims. Each generation, resized extent and participating alias
must satisfy the original record. Fork inherits private snapshots of the
claims and privilege selection. [Registration and check selection](../src/access_policy.rs)

## Use the matching ownership and query operations

For a lifetime-assured record, owner free or moving resize can reclaim storage
without a counted-reference phase. Slabs never attach a count array for it,
and sampled and large objects have no counted owner. The lifetime claim
overrides the process's compiler-counted baseline. Typed and generic
increment/decrement calls on managed storage are fatal. NULL and unmanaged
references retain silent behavior. Coverage alone permits real counted
references through matching typed calls. [Reference models](REFERENCE_COUNTS.md)

Coverage-driven typing applies whether or not the process enables strict checks.
Covered storage rejects generic free, resize, sized/aligned release, references
and address queries. Supply the correct entry version and a matching known
descriptor or known directed alias. Unknown descriptions and reference-warning
tolerance do not weaken the rule. Internal moving-resize retirement uses the
validated original record.

```c
size_t __typed_alloc_v1_malloc_usable_size(const struct typed_alloc_descriptor_v1 *,
                                         const void *allocation_base);
size_t __typed_alloc_v1_malloc_object_size(const struct typed_alloc_descriptor_v1 *,
                                         const void *allocation);
uint32_t __typed_alloc_v1_access_assurances_checked(
    const struct typed_alloc_descriptor_v1 *, const void *allocation_base);
int __typed_alloc_v1_describe_checked(const struct typed_alloc_descriptor_v1 *,
                                     void *, struct typed_alloc_descriptor_v1 *);
size_t __typed_alloc_v1_canonical_type_checked(
    const struct typed_alloc_descriptor_v1 *, void *, char *, size_t);
```

Only object-size accepts ordinary slab or sample interiors. The other calls
take an exact held base. Managed non-NULL inputs need readable descriptors,
even for unassured storage. Output, NULL and short-buffer behavior follow the
[corresponding queries](CONTRACT.md#query-live-or-reference-held-storage).
The descriptor-free forms, including the base-only fast object-size query,
cannot be used for covered storage.

## Select the check rate

| Check | Condition for sampled or omitted checking |
| --- | --- |
| Direct active canary on a slab or guarded sample | All three claims select a fresh uniform draw for each applicable check. |
| Write-after-free zero scan before slab reuse | Lifetime and coverage together select a fresh draw. |
| Padding zero scan | Bounds alone omits the scan. Padding still has to be initialized. |
| Inactive and adjacent canaries, erasure, guards, quarantine and integrity checks | Retain their own rules. |

`CONFIG_TRUSTED_CANARY_SAMPLE_RATE=N` gives each eligible draw probability
1/N in the existing locked allocator RNG. The default is 10000. Choose
1–1000000. One checks every eligible operation. More than one draw may occur
during a call. Mandatory zeroing at free, allocation and calloc follows its
own configuration. Sampling has no detection deadline and establishes no
evidence that a claim is true. Hardware tagging alone does not exempt padding
checks. [Canary lifecycle](CANARIES.md)

## Privileged selection

```c
irralloc_enable_privileged_with_flags(
    IRRALLOC_PRIVILEGED_GUARD_OPT_OUT | IRRALLOC_PRIVILEGED_TRUSTED_OPT_OUT);
```

`GUARD_OPT_OUT` (1) restores the usual guarded-sample rate.
`TRUSTED_OPT_OUT` (2) forces eligible build-enabled direct canary, padding and
zero-scan checks, including on earlier allocations. Without the second flag the
ordinary assured check rules still apply in privileged mode. The flags form
and the existing 0/1 API both select the same irreversible process choice.
Unknown bits give `EINVAL` and a repeated valid activation gives `EALREADY`.
Success preserves errno. `irralloc_privileged_flags()` reports the flags;
the status query distinguishes inactive from active with mask zero.

The diagnostic override keeps uncounted ownership, strict typed coverage,
privileged address retirement and adjacent checks in force. It cannot enable
checks omitted from the build. [Privileged policy](RUNTIME_POLICY.md#privileged-allocation)

## Check the implementation

The native access-assurance fixtures exercise registration races, resize,
release, aliases, checked queries, fork and placement. Reuse fixtures require
the intended diagnostic from bounded checks, with mandatory erasure and
inactive tags still validated. The Miri harness covers the corresponding
Rust state transitions with modeled mappings. Kernel protections and native
C/C++ calls use native fixtures.
[Verification](VERIFICATION.md) · [Miri scope](MIRI.md)
