# Compiler integration and privileged policy

irralloc exposes cooperative process policies for compiler instrumentation and
applications that manage ownership explicitly. Compiler instrumentation adds
calls to allocation/reference interfaces; the allocator itself supplies no
compiler plugin. A dynamically linked shared object (DSO) can participate through
the same public interface.

Compiler instrumentation crossing C/C++ and DSO boundaries can register explicit
aliases and counted allowances. These controls change documented checks for named
allocations or identities; callers still supply type information and synchronize
ownership. The Rust GlobalAlloc adapter uses one process routing identity;
it does not register aliases/allowances or enable compiler reference management.

## Explicit aliases

Independent [compiler access assurances](TRUSTED_ACCESS.md) can be selected for
a known type before its first routed allocation. The policy belongs to its
permanent type/entry record. Aliases do not merge those claims. Lifetime claims prohibit allocator reference
calls, and coverage requires known typed operations. See the linked contract
for sampled diagnostics and the privileged opt-out.

```c
int __typed_alloc_v1_allow_alias(const struct typed_alloc_descriptor_v1 *base,
                               const struct typed_alloc_descriptor_v1 *supplied,
                               int bidirectional);
```

Zero registers base -> supplied; one registers both directions atomically.
Registration is idempotent, permanent, non-transitive and always open, including
later DSO registration. A->B and B->C do not imply A->C. The compiler emits every
legitimate pair. The allocator copies scalar opaque identities, without retaining
text pointers or inferring language rules. There is no lockdown API.

Pairs apply to free, realloc and references. They do not merge slab placement,
rewrite records, infer cross-compiler identity or bypass entry versions/geometry/
lifetime. Realloc through an alias preserves the original record. Returns 0,
-1/EINVAL for an invalid direction argument or -1/ENOMEM for metadata exhaustion.
Descriptors retain ordinary validity/readability obligations. Success preserves
errno. Developers mixing identity schemes must arrange registration tables.

## Scoped refcount bypass

```c
struct irralloc_refcount_unsafe_token t = irralloc_refcount_unsafe_allow(p);
opaque_uninstrumented_call(p);
irralloc_refcount_unsafe_revoke(t);
```

Only allow/revoke are needed. Each allow issues an independent opaque token with
an allocation address and never-repeated serial. Interiors resolve to the object.
Registration excludes the object's one-past address, canary and page padding;
zero-size storage accepts its base only.
In-place large resizing updates existing registrations to the retained logical
extent, including inactive permanent identities. Reference-held shrink tails
remain registered; unreferenced discarded tails do not.
Repeated allows are counted; nested calls can revoke in any order. The compiler
must retain and revoke each token on normal and exceptional exits. Tokens never
authorize a later allocation reusing the address.

While any allowance remains, **explicit free** disregards references for that
allocation. Type, version, canary, geometry and owner checks still apply. Internal
moving-realloc retirement does not use this bypass. Permissions are allocation-wide
across threads. Correct frees and prevention of later payload/reference operations
on forcibly reclaimed storage are developer obligations.

Revoke does not dereference the payload and works after free. A tracked duplicate
revoke or invalid token is always fatal, independent of warning flags. Unmanaged/
no-longer-mapped input silently returns a zero token or ignores an unknown revoke.
An outstanding issued token remains revocable after unmap. Privileged large
addresses retain one inactive identity after all tokens are revoked because their
reservation is permanent. Normal token records recycle. Active count zero restores
the normal free fast path. Metadata exhaustion returns `{0,0}` and ENOMEM;
compilers must handle failure. Other successful/no-op calls preserve errno.
Fork inherits a private allowance snapshot: compiler cleanup must account for
references/allowances belonging to threads absent in a child.

## Destructive retirement

`irralloc_set_zero_on_retire(1)` is a write-once startup choice. Owner retirement
with held references clears their contents immediately. Independently page-sized
storage becomes PROT_NONE and is purged; addresses and count metadata stay
registered. Shared-page storage stays zero and unavailable for reuse; final
release checks for writes before reclamation. Invalid writes can instead fault.
No memory-tag transition is implemented. Missing decrements can retain addresses
and shared-page backing indefinitely.

Accessible contents after free are deliberately not promised. This mode cannot
coexist with compiler ownership. Choosing zero freezes default retention.
These private process choices are fork snapshots, distinct from the sealed
process-family type policy. Invalid 0/1 arguments return -1/EINVAL; repeated valid
selection returns -1/EALREADY; success preserves errno.

## Privileged diagnostic opt-out

`irralloc_enable_privileged_with_flags(flags)` selects the same irreversible
activation as the existing 0/1 API. GUARD_OPT_OUT (1) and TRUSTED_OPT_OUT (2)
are independent. The latter restores every eligible build-enabled direct canary
and WAF scan rather than the compiler-assured lottery. It does not enable
reference counts for uncounted records or weaken coverage-driven typing.
`irralloc_privileged_flags()` reports the selected flags. Invalid bits fail with
EINVAL; repeated valid activation fails with EALREADY. Selection is atomic and
fork inherits a private snapshot. [TRUSTED_ACCESS.md](TRUSTED_ACCESS.md) defines
exact scope and preserves the separate guard/retirement rules below.

## Privileged allocations

`irralloc_enable_privileged(guard_opt_out)` irreversibly changes new allocations.
The 0/1 choice is made only at activation; repeated valid calls return
-1/EALREADY. Existing objects retain their per-object mode; a slab shared with a new
privileged neighbor can subsequently drain as a whole. New realloc replacements
follow current mode.

Zero forces every eligible shared small allocation to attempt a guarded sample.
Eligibility retains single-page sampling size/alignment limits; other classes
keep normal canary/ownership checks. Full pools and recoverable sample setup
failures silently fall back to the matching typed slab. One keeps ordinary
CONFIG_GUARDED_SAMPLE_RATE sampling. Neither changes mandatory segregation.

Freed privileged addresses are never handed out again. On first privileged
reclamation a slab leaves reusable lists and drains existing live objects and
references. Old dead quarantine entries are drained too. Exclusive full slot
pages may be discarded early; the whole empty slab is protected and purged.
Samples retire permanently. Large mappings discard backing and keep inaccessible
reservations. Virtual space is traded for fewer reused addresses; metadata and
sparse live objects still consume physical memory.

Slab allocations record their ownership model before publication. Count arrays
are attached lazily by the first reference operation. Capacity, metadata and
recoverable resource exhaustion return ENOMEM. Required protection, corruption
and ownership violations retain their fatal contracts.
`irralloc_last_allocation_failure()` reports the calling thread's last allocation
attempt: NONE=0, RESOURCE=1, CAPACITY=2, METADATA=3. It supplements errno rather
than replacing it. Other API errors are not allocation failures.

`irralloc_get_privileged_status(&status)` copies seven uint64_t fields: enabled,
guard_opt_out, guard_attempts, guard_fallbacks, allocated_bytes, retired_bytes,
restart_recommended. This is a 56-byte structure aligned to 8; output must be
aligned/writable. NULL returns -1/EINVAL. Counters are saturating approximate
concurrent snapshots. Guard counts cover forced attempts/fallbacks. Claimed slab
bytes count once at first participation. Retirement includes the unusable slab
remainder when draining starts. Sample/large accounting includes reserved guards.
These measure virtual capacity/waste, not resident memory.

Restart advice is conservative, sticky and evaluated on polling. Mode age must
be at least five minutes. At least 75% of cumulative claimed bytes must be retired,
with material waste min(1 GiB, one eighth of a pressured class capacity), plus a
class high-water mark at least 75% of capacity or 16 TiB retired reservations.
The class high-water mark includes guard slabs and is observed when a slab first
participates in privileged mode, even if the class was populated before activation.
The observation window starts only after all conditions, including mode age,
are satisfied. They must persist across observations for another minute; a live
burst resets the observation window. This avoids reacting to a few sparse dead slabs,
without guaranteeing freedom from application-specific restart loops. The daemon
decides when to serialize state and launch a replacement. Advice itself does
not fail allocations or restart the process.
