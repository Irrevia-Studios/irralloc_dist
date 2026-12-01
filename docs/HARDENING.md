# Protection coverage and limits

irralloc checks allocation ownership, type/interface version and applicable
canary state before owner mutations. Canaries are reserved values that expose
some overwrites when compared. Guard pages are inaccessible mappings around
selected storage; quarantine delays address reuse after reclamation.
Protection coverage depends on the allocation path,
configuration and platform.

## Storage mechanisms

| Mechanism | Observable scope | Limit |
| --- | --- | --- |
| Separate metadata | User payloads and allocator state occupy different reservations. | Arbitrary process memory access or metadata corruption remains outside a safety guarantee. |
| Slab canaries | Applicable base, slab reference-interior and checked slab-query operations validate eight trailing bytes; complete access claims select a direct-check lottery. Reclaimed shared slots carry separately keyed inactive canaries checked before release/reuse. | First byte is zero (56 random-looking bits); separate zero-padding scans cover recorded class slack. Sampled interior-size queries and deliberately cleared retirement skip the canary. Sampling has no fixed detection deadline. |
| Zero and reuse checks | Final slab reclamation clears usable bytes; reuse can detect changed bytes. | Some freed slabs remain writable; a stale pointer after reuse has no permanent generation check. |
| Quarantine | Delays slot, empty-slab and mapping reuse. | Counts operations and has finite configured capacity. |
| Guarded mappings | Large allocations have inaccessible randomized neighbors. | Guards do not remove alignment padding or size rounding. |
| Typed slabs | All interned type/entry records have separate, permanently assigned slabs and sampled pages, even when arena assignments coincide. | Same-type stale-pointer reuse remains possible; large mappings eventually unmap. |
| Private small-type regions | Selected known identities additionally have separate permanent small-class regions. | Private virtual space is bounded; default slab segregation does not use that identity limit. |
| Sampled pages | Eligible shared small allocations can have two inaccessible page neighbors. | Sampling is bounded and best effort. |
| Extra references | Retired storage stays registered until final counted release. | Lost references retain memory; callers synchronize payloads and language lifetimes. |

## Shared policy and metadata access

On ordinary Linux, the process policy uses a memfd created with MFD_NOEXEC_SEAL
and confirmed F_SEAL_EXEC, then sealed against growth, shrinkage and future
writes. It has a read-only inherited mapping and a writer alias excluded from fork. Unsupported
creation or sealing aborts. The automatically detected
[runtime compatibility path](GVISOR.md) permits only its listed, diagnosed
exceptions and has weaker policy-view and fork isolation.
This does not establish resistance to arbitrary code execution in the owner.

Memory protection keys (MPK) are attempted by default. Failed key allocation or
pkey_mprotect falls back
to ordinary mprotect unless `CONFIG_ENFORCE_METADATA=true` requires success.
Detected-runtime fallback reports unavailable MPK; enforced metadata failure
reports its MPK requirement. A working key denies metadata writes outside
allocator access scopes; those scopes are thread-local. Ordinary fallback does
not provide the same between-call write restriction. Kernel guard advice is optional and bounded;
PROT_NONE remains the baseline for inaccessible reservations.

## Compiler and link profile

Native C/C++ uses full link-time optimization (LTO), control-flow integrity
(CFI) with normalized integers, undefined/bounds/integer
sanitizer traps, stack guards, Control-flow Enforcement Technology (CET) entry
instrumentation, FORTIFY_SOURCE=3,
stack-clash protection, zero initialization of automatic variables, hidden
visibility and no-PLT requests. Named older-language/reserved-ABI warning
exclusions accompany `-Weverything` and default `-Werror`.

Rust uses optimization level 3, one codegen unit, release overflow checks,
abort-only panics, PIC, stack protection, CFI integer normalization and CET.
Rust bitcode, LLVM's serialized intermediate representation, carries deferred CFI tests into the final full-LTO Clang/LLD link.
The converter recombines all split Rust units, preserves attached type metadata,
protection intrinsics and module flags, checks the split ThinLTO routing
registry's types against retained attachments, and removes that registry before
writing a regular full-LTO summary. Rust's own earlier LTO stage
remains disabled so native callback targets are visible when CFI is lowered.
The final IR must contain both native and Rust definitions in the regular
module. See [FULL_LTO.md](FULL_LTO.md). Matching core and compiler_builtins are rebuilt
with that target profile. Host fixtures use installed std and Rust fat LTO;
they do not establish allocator CFI coverage.

Production explicitly disables Rust UB checks, strict-init checks, extra const
checks and debug assertions. The optimized UB test profile enables all four for
target code, rebuilt core and host fixtures. These checks detect selected
violations; they do not cover every form of UB or replace pointer proofs.

Every C++ compile receives both standard-library settings: libstdc++
assertions and libc++ FAST hardening, with libc++ DEBUG mode in UB tests. Application compilation and precompiled library
routines need their own checks. `_GLIBCXX_DEBUG` containers are not enabled.

Native array bounds use `-fstrict-flex-arrays=3`; cast CFI includes
`cfi-cast-strict`, which is not part of Clang 23.1.6's `-fsanitize=cfi` group.
C++ inline
definitions have hidden visibility. Register clearing retains exactly `-fzero-call-used-regs=used`.

The shared DSO uses RELRO, BIND_NOW, NOOPEN, a nonexecutable stack, retpoline PLT,
a SHSTK property request and a restricted export map. LLD treats warnings as
errors, omits unused dependencies, uses link optimization level 3, sorts common
symbols and packs relative relocations. The SHSTK note can be requested by the
linker without establishing hardware enforcement. Production strips all private
symbols; test artifacts retain them. Trap
instrumentation does not link a sanitizer runtime. Rust panics reach the
nonallocating tagged fatal path. A compiler-generated stack-failure edge can
still use the PLT despite the no-PLT request.

## Internal Rust layout

Internal sampling, region/quarantine, domain, metadata pool, allowance registry,
RNG and state structs use Rust representation with the build's recorded random
layout seed. Mutexes retain 64-byte alignment; read-only state and policy pages
retain 4096-byte alignment. Page size comes from alignment rather than manually
sized padding around reordered fields. Public descriptors, tokens, status and
mallinfo records keep their C representation; transparent wrappers stay transparent.

Pool records assert alignment within the pool's eight-byte allocation rule.
Region tables use the compiled Region size for strides and capacity. Zero-filled
mapping initialization still requires every field's zero bit pattern to be valid;
field order provides no exception to that requirement. Private ELF metadata records
policy offsets for fixtures. It is localized by the export map and its symbols
are stripped from production. Layout randomization does not validate pointers.

## Native callback boundary

An application's new_handler can belong to code with a different instrumentation
policy. One private C++ wrapper exempts that callback from indirect-call CFI and
the function sanitizer. Other native checks remain enabled. The callback must
still satisfy the C++ new_handler contract. Exceptions stay in C++ and do not
unwind through Rust. The verifier exercises instrumented throwing and returning
handlers and requires an incompatible application call to trap outside this
boundary; this does not establish that every valid instrumented handler would
otherwise trap.
Cross-DSO CFI is unsupported; uninstrumented external code lies outside the
allocator's combined compilation unit.

## Evaluation limits

Compiler CET instructions do not prove hardware shadow-stack or indirect-branch
enforcement. MPK success requires compatible CPU/kernel exposure. LA57 pointer
placement requires an active five-level address space. The test boundaries
are described in [VERIFICATION.md](VERIFICATION.md).

irralloc does not make unsafe programs memory-safe or guarantee the safety of
every operation. Rust, sanitizer checks and successful tests do not establish
comparative security superiority or formal correctness. Foreign pointer validity,
payload synchronization and C++ object lifetime remain caller obligations.
Allocator operations are not async-signal-safe. See [UNSAFE.md](UNSAFE.md) and
[security.md](../security.md).
