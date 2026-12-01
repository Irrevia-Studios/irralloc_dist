# References and storage lifetime

irralloc can retain storage while a program holds explicitly counted references.
An owner is the allocation responsibility created by an allocation call; an extra
reference records another use that must finish before storage can be reclaimed.
Retirement releases the original owner while preserving reference-held storage.

The default manual model separates original ownership from extra references.
Allocations start with zero extra references. Free or successful moving realloc
retires held storage until the final decrement, regardless of elapsed time.
Zero-size, typed, aligned, isolated, sampled and large allocations participate.

```c
void irralloc_refcount_inc(void *pointer);
void irralloc_refcount_dec(void *pointer);
void __typed_alloc_v1_refcount_inc(const struct typed_alloc_descriptor_v1 *, void *);
void __typed_alloc_v1_refcount_dec(const struct typed_alloc_descriptor_v1 *, void *);
```

NULL and unmanaged pointers are silent no-ops, including with warnings-as-errors.
Ownership lookup precedes descriptor access. This accommodates instrumentation
crossing opaque code; mixing allocators in one address space remains unsupported.
Managed interiors resolve to their containing allocation. The descriptor should
name that allocation or a registered alias, rather than the interior field type.
One-past addresses and canary bytes do not denote references; zero-capacity
storage accepts its base only. Invalid state inside allocator reservations can
still be rejected. Large objects removed from the table become unmanaged to
reference operations.

Acquisition requires an owner or an existing reference throughout the call.
Stale pointers cannot acquire a new lifetime. Counts neither synchronize payload
access nor extend C++ object lifetime after destruction.

The Rust GlobalAlloc adapter uses one process routing identity and does
not acquire extra references or enable compiler management. Its allocations
follow the mode selected for new allocations, just like native entries. Rust
references alone do not update these counters.

## Compiler-assured uncounted lifetime

An immutable LIFETIME access assurance selects compiler-owned lifetime with no
allocator reference counts. It overrides the process's counted-owner baseline.
Slabs never attach reference arrays for that record, and sampled/large records
start without a counted owner. Typed and generic reference calls are fatal;
coverage-only claims retain real counters but require typed calls. Unsafe
allowance registration is rejected for either lifetime or coverage claims.
Privileged diagnostic opt-out does not change this model. See
[TRUSTED_ACCESS.md](TRUSTED_ACCESS.md).

## Manual ownership

Reference-count arrays are lazy for count-capable slab allocations, including
compiler-counted and privileged modes. Lifetime-assured records are uncounted. Allocation records its ownership model in one bitmap bit
per slot. Until the first increment or decrement, lookup reconstructs the manual
zero-extra or compiler one-owner baseline without a counter-array reservation.
That first call validates ownership, type, canary and lifetime, then attaches
bounded count storage under the same class lock and applies the operation.
An initial decrement therefore warns in manual mode and collects in compiler
mode. Counters cannot acquire a lifetime after reclamation.

Once attached, the array remains until the whole slab is released, including
when a live manual allocation's extra count returns to zero. Reused entries are
cleared and receive the new allocation's stored model. Sampled and large objects
reuse their inline reference/owner/resize state and require no separate count
allocation. Free without extra references does not update a count. Ownership checks, metadata lookup and model storage remain part of that path.

| State | Count | Storage policy |
| --- | --- | --- |
| Owned | 0 or more extras | Decrement to zero does not release original ownership. |
| Retired by free or moving realloc | 1 or more extras | Retain registration and usable contents by default. |
| Final retired decrement | Reaches zero | Begin ordinary reclamation and quarantine. |
| Unmatched decrement at zero | Stays zero | Warn of a potential leak and retain the live original owner. |

Underflow does not wrap or fabricate a free. The caller may still release the
owner later. CONFIG_WARNINGS_ARE_ERRORS=true makes underflow fatal. Missing
free/decrements can retain memory indefinitely. Another owner free/realloc on
retired storage aborts. Existing references can be copied after ordinary
retirement. Held storage remains queryable under the query contracts.

## Compiler-managed ownership

`irralloc_set_compiler_managed(1)` selects a different model for **new**
allocations: the initial owning reference is included in a count of one.
Dropping the final reference collects without free. Explicit free drops one
counted owning reference; remaining references are owners and retain storage.
There is no separate manual-owner retirement bit in this model. A further free
must release a distinct owned reference, never the same ownership twice. The
compiler must lower ownership transfers and source free consistently.

```c
irralloc_set_compiler_managed(1); /* Once, before instrumented work starts. */
void *p = irralloc_malloc(8);     /* One owning reference. */
irralloc_refcount_dec(p);        /* Final release collects it. */
```

The setter accepts 0/1 once, returning 0 or -1/EINVAL/EALREADY. Choosing zero
freezes manual behavior. Existing allocations keep their model. This private
choice is inherited as a fork snapshot; later parent selections do not propagate
to existing children. Compiler ownership and destructive retirement cannot both
be enabled; incompatible activation returns EINVAL without consuming the choice.
This is cooperative reference counting, without cycle collection or a compiler
plugin supplied by the allocator.

## Realloc

Moving replacements start at zero manual extra references or one compiler owning
reference. Old storage retains its other references after success. Failure
preserves the old owner/count/storage. Same-class and in-mapping returns retain
the model/count. Moving large allocations use allocate/copy/retire; old storage
remains retained until its final reference is released. Referenced
in-place shrinking retains the previously usable tail. Reference operations
continue to resolve interiors in that retained extent, so existing tail references
can be copied and released after shrinking or owner retirement. Unsafe allowance
tokens registered there track the retained extent too. Usable-size queries still
report the new requested size. The final manual extra-reference release clears
any retained tail beyond that size, making it checked allocator-owned padding.
Compiler-managed references remain owners, so nonfinal decrements preserve
their retained tail until an exclusive resize or final reclamation.
Page-rounding padding outside the logical/retained
extent is not referenceable, including for small over-aligned requests routed
through the large-allocation table.

No immutable payload snapshot is promised. Moving resize marks the old owner
busy; conflicting owner operations abort. References and read-only queries keep
their contracts. Fork drains admitted moving resizes before taking metadata locks.

## Type policy and diagnostics

Known identities must match or have an explicitly registered allocation-type to
supplied-type alias. Entry versions are independent and always checked. Strict
reference checking is selected by any FREE, REALLOC or REFCOUNT bit; see
[CONTRACT.md](CONTRACT.md).

Reference mismatches are fatal by default. Diagnostics identify inc/dec and say
`possible strict-aliasing violation` for a base pointer. An interior mismatch
instead says `interior reference type does not match containing allocation type`:
opaque code can obscure the containing type without establishing an aliasing bug.

CONFIG_TOLERATE_REFCOUNT_TYPE_MISMATCH=true warns and still performs lifetime
bookkeeping. CONFIG_WARNINGS_ARE_ERRORS=true overrides tolerance.
`irralloc_suppress_interior_reference_warning(1)` suppresses only tolerated
interior printing; zero restores it. It cannot enable tolerance, suppress fatal
errors or relax entry versions/free/realloc checks.

The maximum count is 268,435,455. Overflow, invalid owned state, entry-version
mismatch and explicit reference-metadata exhaustion remain fatal. Either first
reference operation can require count storage; exhaustion aborts that operation
before changing the count. Ordinary allocation/free/realloc do not reserve
count arrays for an allocation that has never used the feature. Four-byte entries share
the bounded pool with types, aliases and tokens. Detached arrays recycle only
after whole-slab release. Samples and large entries hold counts inline.

Destructive retirement and counted uninstrumented-code allowances are separate
opt-ins; see [RUNTIME_POLICY.md](RUNTIME_POLICY.md). Neither changes default
retention. Quarantine delays begin after actual final reclamation.
