# C and C++ allocation contracts

Use the [public header](../include/irralloc.h) for declarations and the
[export map](../native/exports.map) for symbol families. Standard-family
symbols replace the platform allocator. `irralloc_*` names explicit calls.
Descriptor-first `__typed_alloc_v1_*` calls associate allocations with a type
and an entry version. The target is x86-64 Linux ELF LP64, with 64-bit
`long` and pointers and 32-bit `int`.

## Allocate, resize and release

| Operation | Caller input and result |
| --- | --- |
| `malloc`, `calloc` | Successful storage is at least 16-byte aligned. `calloc` rejects multiplication overflow and zeroes the requested extent. |
| Zero-size allocation | A successful result is freeable. Ordinary 16-byte entries use inaccessible zero-size slots. Over-aligned entries can have positive capacity. |
| `realloc`, `reallocarray` | Supply the owned base or NULL. The allocator validates ownership, applicable type/version and canary before a fast return, overflow rejection or mutation. Failure preserves the original allocation. |
| Resize to zero | Allocates a freeable zero-size replacement and releases the old owner only after success. |
| `free` | Supply the exact owned base. NULL is a no-op. Counted references can defer reclamation. |
| Sized deallocation | Supply the original requested size. The allocator checks the rounded class or large size. Aligned-sized forms also check alignment and geometry. |
| `aligned_alloc` | Alignment is a nonzero power of two. Sizes that are not multiples of the alignment are accepted. |
| `posix_memalign` | Alignment is a power of two at least `sizeof(void *)`. The output address must be aligned and writable. A recoverable failure returns an error number and leaves the output and errno unchanged. |
| `valloc`, `pvalloc` | Return page-aligned storage. `pvalloc` first rounds up and rejects overflow. |

Unallocatable requests, including sizes above `PTRDIFF_MAX`, return NULL with
`ENOMEM`. Invalid allocation alignment gives `EINVAL`. Successful allocation,
resize, free and reference operations preserve errno. A moving resize keeps
the original type, entry version and isolation choice and may reduce alignment
to the ordinary 16-byte minimum. It allocates a distinct replacement, copies
the smaller of the old and new requested sizes and retires the old owner.
A failed in-mapping growth restores the protected tail before returning.
Failure to restore it is fatal.
[Reference behavior during resize](REFERENCE_COUNTS.md#resize-and-retained-extents)

## Supply a descriptor

A version-1 descriptor is 64 bytes with alignment 8. The allocation-entry
version records which API created the object. Generic entries use 0. Typed
allocations use 1 even with an unknown descriptor.

| Field | Required value |
| --- | --- |
| `abi_version` | 1 |
| `flags` | `TYPED_ALLOC_KNOWN` (1) and `TYPED_ALLOC_CONTAINS_POINTER` (2) are the only supported bits. |
| `identity[32]` | The full type identity. An all-zero digest can be known when the KNOWN flag is set. |
| `object_size`, `object_alignment` | Recorded layout. Nonzero alignment is a power of two. |
| `canonical_type` | Optional readable NUL-terminated text, up to 1 MiB before NUL. The first interned text is retained. |

NULL or a valid flags-zero descriptor denotes unknown type (type 0).
An unknown descriptor has zero identity, size and alignment and uses the
canonical text `unknown`. Conflicting flags or layout for a known identity
and entry version abort. Descriptor layout is metadata. Typed aligned calls
take their allocation alignment explicitly.

The header exposes allocation-size and alignment attributes to supporting
Clang and GCC frontends. Dependent bounds attributes, where available, describe
return extents and output buffer capacities without changing the pointer ABI.
`posix_memalign` uses an output argument, and `pvalloc` reports its
page-rounded extent through the dependent bound where supported. Build
the application with the relevant compiler mode to check its accesses.
Standalone header fixtures cover C99/C11/C17 and C++11/14/17/20 on Clang
and GCC, including C++ configurations before aligned-new syntax.
[Compiler assurances](TRUSTED_ACCESS.md) · [Header checks](../tests/development_check.py)

### Aligned and sized typed operations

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

Typed aligned allocation follows the ordinary alignment, size and error rules.
Typed `posix_memalign` rejects null or misaligned output, invalid alignment and
unallocatable sizes before it interns the descriptor. A sized free checks the
type, entry version and rounded size. The aligned-sized form also checks
geometry. Supply the original requested size and alignment. NULL skips
descriptor and geometry validation. Unsized typed free also accepts either
aligned allocation form.

### Typed C++ deletion

Prefix the original Itanium ABI symbol with `__typed_alloc_v1_`. Each adapter
takes the descriptor first, returns `void` and is `noexcept`.

| Form | Original symbols | After the descriptor |
| --- | --- | --- |
| Scalar and array | `_ZdlPv`, `_ZdaPv` | Allocation base |
| Sized | `_ZdlPvm`, `_ZdaPvm` | Base, size |
| Nothrow cleanup | `_ZdlPvRKSt9nothrow_t`, `_ZdaPvRKSt9nothrow_t` | Base, nothrow tag |
| Aligned | `_ZdlPvSt11align_val_t`, `_ZdaPvSt11align_val_t` | Base, alignment tag |
| Sized aligned | `_ZdlPvmSt11align_val_t`, `_ZdaPvmSt11align_val_t` | Base, size, alignment tag |
| Aligned nothrow cleanup | `_ZdlPvSt11align_val_tRKSt9nothrow_t`, `_ZdaPvSt11align_val_tRKSt9nothrow_t` | Base, alignment tag, nothrow tag |

These hooks remain available with `CONFIG_CXX_ALLOCATOR=false`. They enforce
typed-free policy for entry version 1 and check geometry where applicable.
The caller or compiler handles destruction, array cookies and ordinary
delete-expression lowering, then passes the matching descriptor and raw
allocation base. This includes constructor-failure cleanup and polymorphic
deletion. Continuing storage lifetime through references leaves C++ object
lifetime unchanged. [Native implementation](../native/new.cpp)

## Match type and entry version

Compatibility is the default for free and resize. Check the entry version and
the identity. Each has its own rules.

| Supplied identity | Recorded identity | Compatibility | Strict operation |
| --- | --- | --- | --- |
| Unknown | Unknown | Accept | Accept |
| Unknown | Known | Accept | Abort |
| Known | Same known identity or permitted directed alias | Accept | Accept |
| Known | Different or unknown | Abort | Abort |

| Call entry | Recorded entry | Compatibility | Strict operation |
| --- | --- | --- | --- |
| Generic 0 | Generic 0 | Accept | Accept |
| Generic 0 | Typed N | Accept | Abort |
| Typed N | Typed N | Check identity | Check identity |
| Typed N | Different typed M | Abort | Abort |
| Unknown typed N | Generic 0 | Accept | Abort |

Only typed v1 is public. Successful generic resize preserves the recorded
entry and cannot turn an unknown allocation into a known one. Typed resize
with NULL creates an allocation from the supplied descriptor. Typed free
and `free_checked` enforce the same policy. Ordinary free, sized free and C++
delete supply type 0. References accept managed interiors and silently ignore
NULL or unmanaged input. Reference-only tolerance, directed aliases and
coverage requirements have separate contracts. Permanent assignment of small
slabs and samples to one type/entry record applies in every strictness mode.
[Reference diagnostics](REFERENCE_COUNTS.md#type-checks-and-errors) ·
[Process policy](RUNTIME_POLICY.md) · [Slab ownership](ISOLATION.md)

### Set process-family strictness

`__typed_alloc_v1_set_type_checking(mask)` selects FREE (1), REALLOC (2)
and REFCOUNT (4). NONE is zero and ALL is 7. A reference operation is strict
when any of the three bits is set.

| Selection | Result |
| --- | --- |
| First valid call in the original process | 0, preserves errno and freezes all bits |
| Unknown bits | -1/`EINVAL` without recording a choice |
| Valid child call before selection | -1/`EPERM` |
| Any valid call after selection | -1/`EALREADY` |

`__typed_alloc_v1_type_checking()` reads the mask. The convenience strict-free
and strict-reference setters choose zero or their bit and freeze the same
policy. Descendants share the choice and can observe a later parent selection.
Operations that already read the mask retain that decision. Exec begins an
independent policy. On ordinary Linux the writer is excluded from fork and the
private authority page is wiped in children, including raw fork. Matching
numeric PIDs supply no authority. The detected gVisor path requires the
registered libc fork callbacks after initialization.

Allocator use after raw fork or clone outside the registered lock/RNG
contract, in a vfork child, or in a separate process sharing the address
space outside the thread model is unsupported.
[Policy mapping protections](HARDENING.md) · [Runtime compatibility](GVISOR.md)

## Query live or reference-held storage

| Query | Accepted pointer and result |
| --- | --- |
| `irralloc_malloc_usable_size` | Exact held base. Returns requested size, or zero for NULL. |
| `irralloc_malloc_object_size` | Checked slab/sample requested interior or one-past. Returns remaining bytes. Exact registered large base returns requested size. Unknown large or foreign address gives `SIZE_MAX`. |
| `irralloc_malloc_object_size_fast` | Exact slab/sample base. Returns requested size, zero for NULL, or `SIZE_MAX` for large, foreign or uninitialized state. |
| `__typed_alloc_v1_describe` | Exact held base. Copies scalar fields to aligned writable storage with the canonical text pointer cleared. |
| `__typed_alloc_v1_canonical_type` | Exact held base. Returns bytes including NUL. `(NULL, 0)` asks for the length. Short buffers are untouched. |

For coverage-assured records use the [descriptor-bearing queries](TRUSTED_ACCESS.md).
Slab queries check the trailing canary. Samples check it for exact-base
queries. Interior sample queries check membership and bounds. A cleared
retirement can be inaccessible and skips payload canary reads. Large mappings
use their registered size. Held storage stays registered until final release.

Queries report the requested extent, excluding allocator-owned padding.
The allocator initializes that padding to zero and checks it on applicable
release, resize and query calls. A complete zero scan or write from the same
locked operation can cover slab padding initialization. A sampled-out scan
cannot supply that evidence. Bounds assurances may omit padding scans, and
privileged `TRUSTED_OPT_OUT` restores them. Same-class shrink clears newly
relinquished bytes unless references retain the old extent.
[Canaries and padding](CANARIES.md) · [Retention](REFERENCE_COUNTS.md)

## Statistics, I/O and diagnostics

`malloc_trim` releases eligible empty slabs. `mallopt` changes no settings,
`malloc_stats` is a no-op and `mallinfo` returns zero. With statistics enabled,
`mallinfo2` and `malloc_info` report approximate snapshots. The GNU
`malloc_info` alias returns `EINVAL` for nonzero options and preserves errno.
`irralloc_malloc_info` returns -1 and sets `EINVAL` for invalid options or a
null stream.

The native adapter holds the stream lock for one complete XML record.
Statistics callbacks may allocate once metadata locks are released. They must
return normally, preserve disabled cancellation and keep exceptions, nonlocal
jumps and thread exit outside the Rust frames. The native adapter restores
the prior cancellation state after unlocking the stream. Buffered success
leaves later flushes subject to I/O failure. Entropy and diagnostics use libc's
non-cancelling syscall entry. Allocator calls are unsafe under arbitrary
asynchronous cancellation or signal-handler reentry.

Allocator and panic diagnostics use the `[irralloc]` prefix. Compiler and
hardware traps or guard faults can occur without text. Allocator-generated C++
exceptions derive from `std::bad_alloc` and report
`[irralloc] C++ allocation failed`. Nothrow entries return NULL on exceptions.
Application `new_handler` exceptions keep their type and message. A handler
that returns causes a retry.

Foreign pointers, text, output buffers and FILE objects must be valid for
their declared extents and lifetimes. The [unsafe-boundary guide](UNSAFE.md)
records which properties each code path establishes. The
[Rust adapter](RUST.md) documents the distinct `GlobalAlloc` resize and layout
contracts.
