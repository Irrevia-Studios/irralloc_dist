# Compiler access assurances

Compiler instrumentation can establish properties that an allocator cannot
infer from an address. irralloc accepts three independent compiler/caller
contracts for an exact known type and allocation-interface version. It records
them permanently before the first allocation route. The allocator supplies no
proof-producing compiler and does not authenticate these claims; correctness
of a claim is the compiler/caller's responsibility.

## Independent contracts

| Bit | Compiler/caller obligation | Allocator behavior |
| --- | --- | --- |
| `TYPED_ALLOC_ACCESS_BOUNDS` (1) | Covered accesses fit the logical extent, with checked offset/length arithmetic and resized extents accounted for. | Skips trailing-padding zero scans and contributes to eligibility for the direct active-canary lottery. |
| `TYPED_ALLOC_ACCESS_LIFETIME` (2) | Compile-time analysis accounts for every reference and alias across all generations, escapes, transfers, resize and release points. No access survives release and no allocator reference operations are emitted. | Uses uncounted compiler-owned lifetime. Allocator reference operations and unsafe-allowance registration are fatal. |
| `TYPED_ALLOC_ACCESS_USAGE_COVERAGE` (4) | Every access/escape path is accounted for, and all allocation-management calls are instrumented with known descriptors. No uninstrumented path needs a generic operation on the allocation. | Requires known typed allocator operations, independently of the process's compatibility settings. |

The three bits together are `TYPED_ALLOC_ACCESS_ALL` (7); NONE is zero. A known
all-zero identity is valid. Coverage does not prove bounds or lifetime. Lifetime
analysis can cover a foreign call through a correct contract without claiming
that every operation in that library is instrumented. A local analysis finding
no obvious escape cannot establish a whole-record claim.

These properties do not establish alignment, arbitrary foreign-pointer validity,
payload synchronization, language object lifetime or confidentiality. Retained
storage never extends a destroyed C++ object's lifetime. Safe application syntax
alone cannot certify an entire dependency/foreign-access domain. The Rust
GlobalAlloc adapter does not automatically register assurances.

## Uncounted lifetime

A lifetime-assured record never acquires allocator reference counters. Slabs
keep no reference array for that record; sampled and large allocations retain
owner/resize state with no counted owning baseline. This overrides the process's
compiler-managed counted-owner selection. Free and moving resize reclaim the
old storage once their ordinary ownership and geometry checks permit it; no
counted-reference retention is possible.

Both typed and generic increment/decrement operations fail with an allocator
error. They do not initialize a lazy counter, warn-and-continue, or become no-ops.
Unsafe allowance registration is also rejected. Unmanaged/null reference inputs
retain their existing silent behavior. Ownership, allocation-state, type/version,
metadata bounds and synchronization checks remain mandatory.

This is distinct from `irralloc_set_compiler_managed(1)`, whose unassured new
allocations start with one counted owning reference. Coverage without a lifetime
claim still permits real counted references, through matching typed calls.

## Coverage-enforced operations

The original allocation record supplies the requirement, not the descriptor
passed by the current caller. Covered records reject generic free, resize,
sized/aligned deallocation, references and allocation-address queries. A typed
call needs a known matching identity or an explicitly permitted known directed
alias, and the correct entry version. Unknown descriptors and aliases to an
unknown identity cannot bypass this rule. Reference mismatch tolerance and
warning settings cannot weaken it. Lifetime-assured reference calls remain
fatal even when they are correctly typed.

Descriptor-bearing query forms are:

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

Usable-size, assurance and description/text queries require exact bases held
by ownership or a counted reference. Object-size also accepts ordinary usable
slab/sample interiors; large inputs must be exact bases. Null/error, output
extent, canonical-text privacy and short-buffer rules follow the corresponding
existing query. Typed non-null managed inputs require readable descriptors.
These calls validate identity/version even on unassured records and accept
explicit known aliases without transferring their policies.

Descriptor-free queries, including the older `__typed_alloc_v1_describe`,
`canonical_type` and `access_assurances` forms, reject covered storage. The base-only fast
object-size query validates locked slab/sample metadata and reports requested
size. Large and foreign storage keep the unknown result. It is not a substitute for the descriptor-bearing query.
Unsafe allowance registration is rejected for coverage-only records too: it
would contradict the promised absence of an opaque uninstrumented path.

Internal moving-copy retirement is not a generic external free. It retains
validated original metadata and applies the stored ownership model. The
allocator cannot observe arbitrary payload accesses or prove that an
uninstrumented library never received a pointer.

## Sampled validation

All three claims select a fresh unbiased lottery for each otherwise applicable
direct active-canary check in slab and guarded-sample lookups. Lifetime plus
coverage selects the same lottery for the zero-payload scan before slab reuse.
Other masks retain their ordinary checks. The build setting
`CONFIG_TRUSTED_CANARY_SAMPLE_RATE=N` selects each eligible check with probability
1/N, defaulting to 10000. Its range is 1 through 1000000; one checks every time
and zero is rejected. A single API call may perform several eligible checks.

Draws use existing class/sampling RNG streams under their allocation mutexes.
Slabs are permanently type/entry-owned and claims precede first routing, so no
unassured earlier occupant of that slab can acquire a temporal exemption.
Sampled scans do not change mandatory zero-on-free, zero-on-allocation or
calloc behavior. A zero-on-free guarantee describes the erase at reclamation;
a later invalid write can still change those bytes before reuse.

Inactive canaries, adjacent-canary selection, canary writes/reserved bytes,
quarantine, guard pages, privileged address retirement and allocator-integrity
checks remain unchanged. Sampling cannot reconstruct reference counts that
were never maintained. It has no fixed detection deadline, cannot establish
that a claim is correct and does not make invalid access safe.

## Privileged selection

Trusted lotteries also apply in privileged mode by default. The existing
`irralloc_enable_privileged(guard_opt_out)` keeps its 0/1 argument and one-time
activation contract. A new form selects independent flags atomically:

```c
irralloc_enable_privileged_with_flags(
    IRRALLOC_PRIVILEGED_GUARD_OPT_OUT | IRRALLOC_PRIVILEGED_TRUSTED_OPT_OUT);
```

GUARD_OPT_OUT (1) keeps ordinary guarded-sample attempts instead of forcing
them. TRUSTED_OPT_OUT (2) restores every eligible build-enabled direct-canary
check and WAF zero-scan, including on earlier allocations. Unknown bits fail
with EINVAL without consuming selection. Repeated valid activation fails with
EALREADY; successful activation preserves errno. `irralloc_privileged_flags()`
returns the active flags, or zero before activation; the existing status query
distinguishes an inactive process from activation with flags zero.

Both forms select the same irreversible process choice. The opt-out never
recreates counts, changes a lifetime-assured allocation's model, disables
coverage-enforced typing or makes forbidden operations legal. Those are
immutable semantic contracts, not diagnostic exemptions. It does not enable
checks disabled by the build. Ordinary privileged guard/retirement policy and
forced adjacent checks retain their existing rules.

Padding checks are independent of the direct-canary and WAF lotteries. A bounds
claim alone exempts its original allocation record from padding scans. Padding
is still initialized to zero, and privileged TRUSTED_OPT_OUT restores scans.
Hardware tagging alone supplies no exemption.

## Registration, identity and fork

```c
int __typed_alloc_v1_register_access_assurances(
    const struct typed_alloc_descriptor_v1 *descriptor, uint32_t mask);
```

Register a full known identity for typed entry version 1 before its first
small/large allocation route. Descriptor storage and optional canonical text
must remain readable for the call. Registration and routing compete on one
permanent atomic state, preventing retroactive selection even after all objects
are freed. Private-region selection is independent.

Allocation may reuse the original record's frozen mask within one locked
operation. Process ownership and privileged diagnostic choices are read
separately at their existing policy points; caching the mask does not freeze
those choices or borrow an alias record's claims.

| Condition | Result |
| --- | --- |
| First valid selection before routing | 0; preserves errno. |
| Same selected mask, including after use | 0; preserves errno. |
| Change to a selected mask | -1/EALREADY. |
| First routing occurred without selection | -1/EBUSY. |
| Unknown identity or unsupported bits | -1/EINVAL. |
| Permanent record storage exhausted | -1/ENOMEM. |

Explicit zero is immutable too. There is no revocation, reset or
allocation-local override. Every generation, resized extent and participating
alias of the record must satisfy the claim. Directed aliases neither merge
records nor grant the target's claims to the source. Failed replacement retains
the old owner and policy; successful replacement keeps the original record.

Fork inherits private snapshots of registration and privileged choices.
Inherited allocations retain their models and policies; later parent/child
choices do not propagate. Normal allocator fork, reference and payload contracts
still apply.

## Verification scope

Native access-assurance and trusted-access fixtures exercise masks, races,
held unassured references, uncounted release, aliases, checked queries, forbidden
operations, resize, fork and private placement. Reuse fixtures deliberately
write after free to check sampled detection while preserving mandatory erasure
and inactive-canary validation. Bounded lottery tests require the allocator's
specific corruption diagnostic; exhaustion is not accepted as success.

The Miri harness imports bookkeeping modules with modeled OS/state/futex
operations. Its trusted cases cover slab/sample release, coverage-only counted
references and privileged diagnostic selection. It does not execute the native
DSO or validate kernel protection. See [VERIFICATION.md](VERIFICATION.md) and
[MIRI.md](MIRI.md) for execution and evidence requirements.
