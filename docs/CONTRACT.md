# Allocation and type interfaces

The public header, `include/irralloc.h`, defines the C/C++ application binary
interface (ABI). Standard-family symbols replace the platform allocator;
`irralloc_*` symbols name explicit calls; descriptor-first `__typed_alloc_v1_*`
symbols attach type information. The target uses the Executable and Linkable
Format (ELF) and the LP64 data model: `long` and pointers are 64 bits, while
`int` is 32 bits.

A descriptor carries a type identity and layout metadata. An entry version
identifies the allocation interface that created the object. A canary is a
reserved value checked for overwrite. These records support allocator checks;
they do not construct language objects or validate arbitrary pointers.

## Standard-family behavior

| Operation | Contract |
| --- | --- |
| malloc / calloc | Successful storage has at least 16-byte alignment. calloc checks multiplication and zeroes every requested byte. |
| Zero-size allocation | Returns freeable storage. Ordinary 16-byte entries use inaccessible zero-size slots; over-aligned entries can have positive capacity. |
| realloc / reallocarray | Validate ownership, canary and applicable type/version before fast returns, overflow rejection or mutation. Failure retains the old allocation. |
| realloc with size zero | Allocates a zero-size replacement and releases the old owner only after success. |
| free | NULL is a no-op. A non-NULL argument is an owned exact allocation base. Extra references defer reclamation. |
| Sized deallocation | Checks the rounded size class or rounded large size. The original requested size satisfies this check. |
| Aligned allocation | Alignment must be a nonzero power of two. The implementation accepts sizes that are not alignment multiples. |
| posix_memalign | Alignment is a power of two at least `sizeof(void *)`. Output storage must be aligned and writable. Output and errno remain unchanged on failure. |
| valloc / pvalloc | Page-aligned storage; pvalloc first rounds to a page and rejects overflow. Zero requests remain freeable. |

Unallocatable sizes, including requests above `PTRDIFF_MAX`, return NULL with
ENOMEM. Invalid allocation alignment returns NULL with EINVAL. Successful
allocation, realloc, free and reference operations preserve errno. Moving
realloc may reduce alignment to the ordinary 16-byte minimum; it retains the
recorded type, entry version and isolation selection.

`free_sized` and `free_aligned_sized` have explicit `irralloc_*` equivalents.
Aligned delete checks allocation geometry through a private native entry;
that entry does not add a public ABI contract.

`malloc_trim` releases eligible empty slab storage. It leaves reference-held
storage allocated. `mallopt` provides no tuning changes. `malloc_stats` is a
no-op. `mallinfo` always returns zero. `mallinfo2` and `malloc_info` use optional
statistics and approximate snapshots, without a concurrent global accounting
barrier.

For invalid nonzero options, the GNU `malloc_info` alias returns `EINVAL`
directly and preserves errno, matching glibc. The explicit
`irralloc_malloc_info` API returns -1 and sets errno to `EINVAL` for invalid
options or a null stream.

## Descriptors

A version-1 descriptor occupies 64 bytes with alignment 8:

| Field | Meaning |
| --- | --- |
| `abi_version` | Descriptor format; must equal 1. |
| `flags` | KNOWN (1) and CONTAINS_POINTER (2); other bits are rejected. |
| `identity[32]` | Full type identity. A KNOWN all-zero digest is still known. |
| `object_size`, `object_alignment` | Recorded layout metadata; nonzero alignment must be a power of two. |
| `canonical_type` | Optional NUL-terminated text, copied on first intern; at most 1 MiB before NUL. |

A NULL descriptor or a valid descriptor with flags zero denotes unknown type,
called type 0. An unknown descriptor has zero identity, size and alignment.
Unknown text is normalized to `unknown`. Reusing a known identity and entry
version with conflicting flags or layout aborts. Canonical text uses the first
interned record. Layout fields do not construct objects or validate payloads;
over-aligned typed C++ allocation supplies its alignment through the aligned hook.

Typed malloc, calloc, aligned_alloc, posix_memalign and descriptor-first C++ new
record allocation entry version 1, including unknown descriptors. Generic
allocation records entry version 0.
The entry version is independent of the descriptor's format version.

Small slabs and sampled pages are permanently assigned to one interned identity
and entry version. Different known types cannot share or later reclaim each
other's slabs, even when their arena assignments coincide. Generic and typed-unknown
records remain separate. This placement invariant does not depend on strict
checking or private-region selection; see [ISOLATION.md](ISOLATION.md).

## Typed aligned and sized interfaces

Known types can register independent compiler/caller bounds, lifetime and
usage-coverage claims before their first routed allocation. The
[access-assurance contract](TRUSTED_ACCESS.md) defines immutable registration,
allocation queries, races and inheritance. Complete claims select probabilistic
direct active-canary verification, lifetime selects uncounted ownership and
coverage requires known typed operations. The linked contract defines checked
queries, sampled WAF scans and the privileged diagnostic opt-out.

All typed C entries take the descriptor first. The aligned and sized forms are:

```c
void *__typed_alloc_v1_aligned_alloc(const struct typed_alloc_descriptor_v1 *,
                                    size_t alignment, size_t size);
int __typed_alloc_v1_posix_memalign(const struct typed_alloc_descriptor_v1 *,
                                   void **out, size_t alignment, size_t size);
void __typed_alloc_v1_free_sized(const struct typed_alloc_descriptor_v1 *,
                                void *allocation_base, size_t size);
void __typed_alloc_v1_free_aligned_sized(const struct typed_alloc_descriptor_v1 *,
                                        void *allocation_base,
                                        size_t alignment, size_t size);
```

Typed aligned allocation uses explicit alignment, independently of the
descriptor's layout metadata. Its alignment validation, zero-size behavior,
non-multiple sizes and error behavior match `irralloc_aligned_alloc`. Typed
posix_memalign additionally requires alignment of at least `sizeof(void *)` and
aligned writable output storage. It returns EINVAL or ENOMEM on recoverable
failure, preserving output and errno; success also preserves errno. Descriptor
violations have the same fatal behavior as typed malloc. NULL/misaligned output,
invalid alignment or unallocatable request size is rejected before descriptor
interning.

Typed sized frees combine the existing type/entry-version policy with the
rounded size-class or rounded large-size check. Aligned-sized free also validates
allocation geometry. Supply the original requested size and alignment; descriptor
layout fields do not replace those arguments. NULL skips descriptor and geometry
validation. Successful free preserves errno, and extra references defer storage
reclamation after the checks. Existing typed unsized free can release either new
aligned allocation form when no geometry check is needed.

## Typed C++ deallocation adapters

The public descriptor-first delete hooks use the same naming convention as
typed new: prefix the original Itanium ABI symbol with `__typed_alloc_v1_`.
Every hook returns void and is declared `noexcept`.

| Forms | Original symbols | Arguments after descriptor |
| --- | --- | --- |
| Scalar / array | `_ZdlPv`, `_ZdaPv` | allocation base |
| Sized scalar / array | `_ZdlPvm`, `_ZdaPvm` | allocation base, size |
| Nothrow cleanup scalar / array | `_ZdlPvRKSt9nothrow_t`, `_ZdaPvRKSt9nothrow_t` | allocation base, nothrow tag |
| Aligned scalar / array | `_ZdlPvSt11align_val_t`, `_ZdaPvSt11align_val_t` | allocation base, alignment tag |
| Sized aligned scalar / array | `_ZdlPvmSt11align_val_t`, `_ZdaPvmSt11align_val_t` | allocation base, size, alignment tag |
| Aligned nothrow cleanup scalar / array | `_ZdlPvSt11align_val_tRKSt9nothrow_t`, `_ZdaPvSt11align_val_tRKSt9nothrow_t` | allocation base, alignment tag, nothrow tag |

All hooks enforce typed-free identity and entry version 1, with the same type-0
compatibility exception. Sized and aligned forms additionally retain the
corresponding geometry checks. They remain available when global C++ replacements
are disabled with `CONFIG_CXX_ALLOCATOR=false`.

These are raw deallocation adapters. They do not destroy objects, recover array
cookies or change ordinary delete-expression lowering. The caller or compiler
instrumentation runs destruction and passes the allocation base, the descriptor
matching its recorded identity, and the applicable size/alignment. This also
applies to constructor-failure cleanup and polymorphic deletion. Counted storage
retention does not extend a destroyed C++ object's lifetime.

## Type and entry checks

| Supplied identity | Recorded identity | Compatibility | Strict operation |
| --- | --- | --- | --- |
| Unknown | Unknown | Allowed | Allowed |
| Unknown | Known | Allowed | Abort |
| Known | Same known identity or explicit directed alias | Allowed | Allowed |
| Known | Different or unknown identity | Abort | Abort |

| Free, realloc or reference entry | Recorded entry | Compatibility | Strict operation |
| --- | --- | --- | --- |
| Generic 0 | Generic 0 | Allowed | Allowed |
| Generic 0 | Typed version N | Allowed | Abort |
| Typed N | Typed N | Apply identity check | Apply identity check |
| Typed N | Different typed M | Abort | Abort |
| Unknown typed N | Generic 0 | Allowed | Abort |

Only typed v1 is public. Test-only future-version entries check isolation of
entry tags without publishing another ABI. Successful generic realloc retains
the old tag. A live unknown allocation cannot acquire a known type by realloc.
Typed realloc with NULL creates a new allocation using its descriptor.

`__typed_alloc_v1_free` and `free_checked` enforce the same policy. Ordinary C
free, sized free and C++ delete supply type 0. Typed free of NULL skips descriptor
validation. Reference operations also treat NULL and unmanaged pointers as silent no-ops,
and resolve managed interiors. Reference-only tolerance and warnings-as-errors
are documented in [REFERENCE_COUNTS.md](REFERENCE_COUNTS.md). Explicit alias
registration is always open and applies to free/realloc/reference checks; it
does not bypass entry versions or change recorded placement. See
[RUNTIME_POLICY.md](RUNTIME_POLICY.md) for registration, ownership modes,
unsafe tokens, destructive retirement and privileged activation/status.

## Write-once process policy

`__typed_alloc_v1_set_type_checking(mask)` selects any combination of FREE (1),
REALLOC (2) and REFCOUNT (4). NONE is 0 and ALL is 7. The unselected default is 0.
The strict reference rule is `FREE || REALLOC || REFCOUNT`.

| Selection condition | Result |
| --- | --- |
| First valid selection by the original process | 0; preserves errno and freezes all bits. |
| Unknown mask bits | -1 / EINVAL; no selection consumed. |
| Valid child call before selection | -1 / EPERM. |
| Any valid call after selection, including the same value | -1 / EALREADY. |

`__typed_alloc_v1_type_checking()` returns the active mask. The convenience
strict-free setter chooses NONE/FREE; the strict-reference setter chooses
NONE/REFCOUNT. Each freezes the same policy.

The shared read-only choice survives fork. Existing descendants observe a later
original-process selection. Operations that already read the previous mask
are not retroactively checked. An exec creates an independent policy.
The writer alias belongs only to the original process and is excluded from fork.
On ordinary Linux, a separate read-only anonymous authority page is cleared by
`MADV_WIPEONFORK`.
Equal numeric PIDs in nested PID namespaces therefore cannot grant writer access,
including after a raw fork that bypasses registered callbacks.
Required memfd flags and seals are described in [HARDENING.md](HARDENING.md).

The [automatically detected runtime compatibility path](GVISOR.md) has a narrower
contract: it requires the registered libc fork path after allocator initialization
and clears private authority in its child callback. It does not provide the
ordinary kernel-enforced future-write or raw-clone authority isolation. Programs
must respect its cooperative policy-view restrictions; disabling
`CONFIG_GVISOR_COMPAT` retains the ordinary Linux requirements everywhere.

These policy permissions do not establish general allocator safety after an
arbitrary raw fork or clone that bypasses the registered lock/RNG handlers.
Allocator use in a vfork child, or a separate process sharing the address space
outside the normal thread model, is unsupported.

## Allocation queries

| Query | Accepted pointer and result |
| --- | --- |
| `irralloc_malloc_usable_size` | Exact registered base held by the owner or an extra reference; current requested size. NULL gives 0. |
| `irralloc_malloc_object_size` | Checked small/sampled requested interiors, including the requested one-past address; remaining bytes. Exact registered large base gives requested size. Unknown large/foreign addresses give SIZE_MAX. |
| `irralloc_malloc_object_size_fast` | Allocation-base contract; checked slab/sample metadata returns the current requested size. Large/foreign or unavailable state gives SIZE_MAX; NULL gives 0. |
| `__typed_alloc_v1_describe` | Exact held base; copies scalar descriptor fields to aligned writable storage, with canonical pointer set to NULL. |
| `__typed_alloc_v1_canonical_type` | Exact held base; returns bytes including NUL. `(NULL,0)` queries size. Short buffers remain untouched. |

Checked slab queries, including interior-size queries, validate the trailing
canary. Sampled exact-base queries validate their canary; sampled interior-size
queries check membership and usable bounds without reading it. Deliberately
cleared retirement skips payload canary reads because its pages may be
inaccessible. Large mappings use their registered extent rather than a slab
canary.
The base-only fast query validates registered slab/sample storage and does not
subtract interior offsets.
Requested sizes are recorded independently of rounded allocation geometry.
Allocator-owned trailing padding is initialized to zero and checked before
release, resize and eligible checked queries. A nonzero padding byte aborts.
Slab allocation may reuse a complete usable-payload zero scan or clear from
that same locked allocation instead of writing the padding again. A sampled-out
scan supplies no such proof; padding initialization remains required there.
An explicit bounds assurance skips padding validation unless privileged TRUSTED_OPT_OUT
forces it. Hardware tagging and canary build settings do not disable it.
Size queries expose the requested extent so callers cannot use protected padding.
Same-class shrinking clears newly relinquished bytes. Manual extra references
retain their previous tail until the last extra reference is released, when it
is cleared and becomes checked padding. Compiler-managed counted owners retain
the shared tail through nonfinal decrements; a sole owner's explicit resize may
relinquish it. Final reclamation applies the ordinary erasure policy.

Held retired storage remains registered until final reference release.

Foreign descriptors, text, output buffers and FILE objects must be valid for
their documented extents and lifetimes. Numeric address checks cannot make
arbitrary foreign memory readable or writable. Invalid owned-pointer operations
and version or canary violations abort. Identity checks have only the explicit
alias and reference-tolerance exceptions described above.

Statistics FILE callbacks may allocate after snapshots release allocator locks.
Cancellation is disabled across Rust formatting and the caller's state is restored
by the native adapter after Rust returns. Callbacks must return normally and keep
cancellation disabled; exceptions, nonlocal jumps and thread exit must not cross
the Rust frames. A successful buffered write does not guarantee a later flush.
Entropy reseeding and diagnostics use libc's non-cancelling `syscall` entry.
This does not make allocator operations safe under arbitrary asynchronous
cancellation or signal-handler reentry.

## Diagnostics and C++ exceptions

Explicit allocator errors and Rust panic diagnostics begin with `[irralloc]`.
Allocator-generated allocation exceptions derive from `std::bad_alloc`, with
`what()` equal to `[irralloc] C++ allocation failed`. Nothrow entries return NULL
on exceptions. Application `new_handler` exceptions retain their original type
and message. Handlers that return cause allocation to be retried.
Compiler traps, CET faults and direct guard-page faults may have no text tag.

Moving realloc allocates a distinct replacement, copies the bounded live
extent, then retires the old owner. Failed replacement allocation retains the
original owner and contents. Failed in-mapping growth restores the previously
inaccessible tail before returning; failure of that restoration is fatal.
Fixed-address remapping is not used: kernel
failure can remove its destination without restoring the previous mapping.

## Rust GlobalAlloc adapter

The adapter in `rust/irralloc-allocator` uses the typed ABI through a dynamically
linked DSO. Rust supplies valid nonzero layouts and exclusive live bases for
resize/deallocation. Resize preserves the original alignment and old allocation
on failure, copying the minimum old/new requested extent when over-aligned
replacement is needed. A single random process identity keeps its small allocations
in separate slabs through ordinary typed routing, without selecting a private
region through isolate_type. It does not distinguish Rust language
types or change reference/strictness policy. Startup loading and one allocator per address space remain
required; see [RUST.md](RUST.md).
