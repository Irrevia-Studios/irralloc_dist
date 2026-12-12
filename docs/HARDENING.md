# What an irralloc build can check

irralloc validates allocation ownership, type, entry version and applicable
tags at allocator boundaries. Coverage depends on the storage path, active
build profile and deployment platform.

| Mechanism | Checks or limits in operation | Boundary |
| --- | --- | --- |
| Separate metadata | Allocator state lives in reservations separate from payload. | Arbitrary process access or metadata corruption remains outside the safety contract. |
| Canaries and padding | Selected operations validate trailing tags and check recorded padding. Reuse checks the inactive tag for canaried shared slots. | Direct checks may be sampled. Sample interiors and cleared retirement have narrower read paths. |
| Zeroing and quarantine | Default final slab reclamation clears usable bytes. Configured counts delay slot, slab and mapping reuse. | Capacity is finite. Some freed slab storage remains writable. |
| Type/entry placement | Small slabs and sampled pages stay assigned to one record. Selected known records can also get private class reservations. | Same-type stale addresses can be reused. Ordinary large mappings can unmap. |
| Guarded storage | Large mappings and selected sample pages have inaccessible neighbors. | Alignment and rounding can leave slack. Sampling is bounded and best effort. |
| References | Held storage stays registered through final counted release. | Lost references can retain storage. Applications control synchronization and object lifetime. |

[Canary lifecycle](CANARIES.md) · [Allocation placement](ISOLATION.md) ·
[Reference lifetimes](REFERENCE_COUNTS.md)

## Metadata and policy mappings

On ordinary Linux, the type-policy memfd requires `MFD_NOEXEC_SEAL` and
`F_SEAL_EXEC`, and seals against growth, shrinking and future writable views.
Fork inherits the read-only view and excludes the original writer. A separate
authority page is wiped in children. Unsupported required operations abort.
The [detected gVisor mode](GVISOR.md) allows only its listed exceptions. Its
policy-view and raw-clone isolation contract is narrower.

Metadata protection keys (MPK) are attempted by default. A working key
restricts metadata writes outside thread-local allocator access scopes.
Opportunistic allocation or protection failure can fall back to `mprotect`.
`CONFIG_ENFORCE_METADATA=true` requires MPK and never makes that fallback.
Kernel guard advice can add bounded page-table markers. `PROT_NONE` provides
the baseline inaccessible ranges. [OS call boundaries](KERNEL_API.md)

## Compiler and binary evidence

| Boundary | Production profile |
| --- | --- |
| Native C/C++ | Full LTO, closed-unit CFI with integer normalization, UB/bounds/integer traps, stack guards, stack-clash protection, CET instrumentation, `_FORTIFY_SOURCE=3`, zero automatic initialization, hidden visibility and no-PLT requests. |
| Rust target | Optimization level 3, one codegen unit, overflow checks, aborting panics, position-independent code, stack protections, normalized CFI and CET. Matching `core` and `compiler_builtins` are rebuilt. |
| Combined link | RELRO, immediate binding, NOOPEN, nonexecutable stack, retpoline PLT, SHSTK property request, restricted exports and packed relative relocations. LLD treats warnings as errors and omits unused libraries. |
| C++ libraries | Every C++ compile receives `_GLIBCXX_ASSERTIONS` and libc++ FAST. The optimized UB profile selects libc++ DEBUG. ABI-changing libstdc++ debug containers are excluded. |

Native compilation uses strict flexible-array handling, explicit
`cfi-cast-strict`, and exactly `-fzero-call-used-regs=used`. It retains
`-Weverything`, default `-Werror` and named compatibility exceptions.
Compiler-generated stack-failure code can still reach the PLT. Trap
instrumentation does not link a sanitizer runtime. Production strips private
symbols and retains the separate fixture binary for verification.
[Compiler flags](../build.py) · [Full-LTO conversion](FULL_LTO.md)

Production omits Rust UB, strict-init, extra const and debug checks.
The optimized UB profile enables them for target code, rebuilt core and host
fixtures. Host fixtures use installed std and Rust fat LTO. Compiler checks
are scoped to the compiled units. Application and precompiled library code
needs its own instrumentation and assertions.

## Layout and callbacks

Private Rust structs use a recorded random layout seed. Mutexes retain
64-byte alignment, and protected state/policy pages retain 4096-byte
alignment. Public descriptors, tokens, status and stats structures retain
their C layouts. Mapped structures still require valid zero bit patterns,
checked extents and aligned strides. Private ELF fixture metadata records
compiled policy offsets. [Unsafe operation boundaries](UNSAFE.md)

One private C++ wrapper permits the documented application `new_handler`
call across the closed-unit instrumentation boundary. That callback call
site is exempt from indirect-call CFI and the function sanitizer. Other
native checks remain active. Handlers keep their C++ signature, and
exceptions unwind in C++ only. Native fixtures check throwing and
returning handlers and the expected trap outside the exemption.
Cross-DSO CFI is unsupported. [Native adapter](../native/new.cpp)

## Deployment evidence

CET instructions and the SHSTK ELF note describe the binary. Active
shadow-stack and branch enforcement depend on CPU, kernel and loader
policy. MPK requires working keys and kernel support. LA57 placement
requires an active five-level userspace address space. A model, a
startup-rejection test and a test of the active hardware path each have a
different observable scope.

Foreign pointers must be valid, payload access synchronized and C++ object
lifetimes managed by the caller. Arbitrary signal-handler reentry is outside
the allocation contract. Results apply to the tested revision and configuration.
[Verification coverage](VERIFICATION.md) · [Private reporting](../security.md)
