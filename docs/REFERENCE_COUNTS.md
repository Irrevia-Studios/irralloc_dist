# Ownership and reference-held storage

irralloc can keep storage registered after an owner calls free or completes a
moving resize. The allocation's lifetime model determines how references affect
reclamation. Reference counts protect allocator storage. Applications provide
payload synchronization and manage C++ object lifetime.

| Model | Initial ownership | How storage is reclaimed |
| --- | --- | --- |
| Manual (default) | One separate owner and zero extra references | After owner retirement and the last extra decrement, in either order. |
| Compiler-managed counted | One counted owning reference | Free or decrement releases one owning reference. The final release reclaims storage. |
| Lifetime-assured | Uncounted ownership for the registered type/entry | Owner release reclaims storage subject to the normal checks. Allocator reference calls are fatal. |

`irralloc_set_compiler_managed(1)` selects counted ownership for new
allocations. The setter takes 0 or 1 once. It returns 0 with errno preserved,
-1/`EINVAL` for an invalid or incompatible choice, or -1/`EALREADY` after
selection. A zero freezes manual behavior. Existing objects keep their
original model. Compiler mode and destructive retirement cannot both be
enabled. Fork inherits a private snapshot of the choice. Cooperative compiler
ownership requires corresponding instrumentation for transfers and release,
and collects only the final reference. [Process policies](RUNTIME_POLICY.md)

A lifetime assurance overrides the process counted choice for that record.
Both typed and generic reference operations on that storage are fatal.
Coverage-only assurances keep the applicable count model and require known
typed calls. Either lifetime or coverage prohibits unsafe allowance
registration. The privileged diagnostic override leaves these contracts in
force. [Access assurances](TRUSTED_ACCESS.md)

## Acquire and release a reference

```c
void irralloc_refcount_inc(void *pointer);
void irralloc_refcount_dec(void *pointer);
void __typed_alloc_v1_refcount_inc(const struct typed_alloc_descriptor_v1 *, void *);
void __typed_alloc_v1_refcount_dec(const struct typed_alloc_descriptor_v1 *, void *);
```

Hold the original owner or another counted reference throughout the call.
Managed interiors resolve to their containing allocation. Describe that
allocation or a registered alias. One-past, padding and canary bytes are
outside the referenceable extent. A zero-capacity allocation accepts its base.

NULL and unmanaged pointers are silent no-ops, even with warnings-as-errors.
The allocator checks ownership before reading the descriptor. A large
allocation removed from its ownership table is unmanaged. Invalid state
within allocator reservations can still cause rejection. Keep one allocator
per address space. The Rust adapter uses the same process modes, and Rust
language references alone do not increment allocator counters.

### Manual retirement

| Event | Result |
| --- | --- |
| Extra count reaches zero while owner remains | Keep the owner and storage live. |
| Free or moving resize with extras | Retire the owner. Default policy keeps contents and registration. Existing references can be copied and held storage remains queryable. |
| Last extra reference released after retirement | Begin reclamation and quarantine. |
| Decrement while count is zero | Warn and retain the original owner. With warnings-as-errors this is fatal. |
| Owner free or resize after retirement | Abort. |

Missing free/decrement calls can retain memory indefinitely. The
[destructive retirement](RUNTIME_POLICY.md#destructive-retirement) and
[unsafe allowance](RUNTIME_POLICY.md#scoped-refcount-bypass) options change
the retained-payload contract only when explicitly selected.

### Counted ownership

```c
irralloc_set_compiler_managed(1); /* Before instrumented allocations. */
void *p = irralloc_malloc(8);     /* One owning reference on success. */
if (p != NULL) {
    irralloc_refcount_dec(p);    /* Final owning reference. */
}
```

A free drops one counted owning reference. If others remain, they still own
the allocation. Any further free must release a distinct owned reference.

## Resize and retained extents

A failed resize keeps the old owner, count and payload. A same-class or
in-mapping resize retains the model and count. A moving resize keeps any other
references on the source and starts the replacement at the initial policy
for new allocations, using the same recorded type/entry. It copies the
smaller of the old and new requested sizes before releasing the old owner.
During the move conflicting owner operations abort. References and
read-only queries follow their usual contracts. Fork waits for admitted moves.

With count-held shrinking, the former usable tail stays referenceable.
Registered unsafe allowances follow that retained extent. Size queries report
the new requested size. The last manual extra-reference release clears any
retained tail outside that size, making it checked padding. In counted
ownership, nonfinal decrements retain the shared tail until exclusive resize
or final reclamation. Page rounding adds no referenceable bytes, including on
over-aligned objects in the large table. Payload consistency requires
application synchronization.

## Type checks and errors

A known identity must match the recorded identity or a directed alias.
Entry versions are checked independently. Any of the FREE, REALLOC or REFCOUNT
bits enables strict reference checking. By default a type mismatch aborts.
With `CONFIG_TOLERATE_REFCOUNT_TYPE_MISMATCH=true` it warns and completes the
lifetime update. `CONFIG_WARNINGS_ARE_ERRORS=true` overrides tolerance.
[Type and entry rules](CONTRACT.md#match-type-and-entry-version)

Reference diagnostics name increment or decrement. Base mismatches mention a
possible strict-aliasing violation. Interior mismatches say the supplied type
differs from the containing allocation type. The optional
`irralloc_suppress_interior_reference_warning(1)` suppresses only printing
for tolerated interiors. Zero restores it.

The count limit is 268,435,455. Overflow, an entry-version mismatch, invalid
owned state and explicit reference-metadata exhaustion abort. In manual mode
underflow keeps the count at zero.

## Counter storage

A slab records the owner model in a per-slot bitmap and reconstructs the
initial count until the first reference call. That call validates the owner,
type, canary and lifetime under the class lock before attaching count storage
or changing the count. An initial manual decrement warns. An initial
compiler-managed decrement collects. Count arrays use four-byte entries in the
bounded type pool. An attached array survives a zero extra count and recycles
only after whole-slab release. Sampled and large allocations hold count and
owner state inline. Lifetime-assured records never get count arrays.
[Reference implementation](../src/references.rs) · [Pool bounds](CONFIGURATION.md)
