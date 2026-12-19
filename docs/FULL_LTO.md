# Rust bitcode in the combined link

The release build sends Rust and C/C++ intermediate representation (IR)
to one Clang/LLD full link-time optimization (LTO) link. That gives
closed-unit control-flow integrity (CFI) checks visibility into both native
and Rust callback targets. Rust emits deferred LLVM bitcode with
`-C lto=off -C linker-plugin-lto` and native inputs use `-flto=full`.
The Rust-only LTO stage would lower CFI before the native targets are visible.

## Convert the Rust archive

[full_lto.py](../full_lto.py) creates a separate deterministic archive
in the original member order. It checks each deferred bitcode member,
including dependencies, rebuilt core and compiler_builtins. Unexpected
machine code, duplicate or path-bearing names, missing units or lost
metadata reject the conversion.

1. Extract every split unit with `llvm-modextract` and join them with
   `llvm-link`. At most eight units are accepted. Check every unit's
   module flags and the defined objects' type attachments. Count protection
   calls per definition, using the maximum count for ODR implementations
   that coalesce.
2. Check that each entry in `!cfi.functions` remains represented by retained
   `!type` metadata on its owner. Remove the named split-routing registry.
   Full LTO uses the owner's type attachments. Directly retaining the registry
   can introduce undefined `.cfi` references. Compare attachments, offsets,
   module flags and protection intrinsics before and after the rewrite.
3. Use LLVM `forceattrs` to apply `"zero-call-used-regs"="used"` to every Rust
   definition. Declarations are excluded. Check the converted definitions and
   the final optimized module. LLVM-generated jump-only CFI thunks are
   validated separately because they have no return epilogue.

The emitted summary is a regular full-LTO summary:

```sh
opt -passes=no-op-module --thinlto-bc=false --module-summary=true \
    --thinlto-split-lto-unit=true zeroed.bc -o member.o
```

The pinned LLVM 23.1.8 tools check the summary's split-unit flag (bit 3).
An empty summary is accepted for modules with no global values. Actual
pinned Rust inputs carry `ThinLTO=0`. Unexpected `ThinLTO=1` is rejected.
A missing summary fails LLD's split-unit consistency check. Conversion
retains the sanitizer, CFI normalization, overflow, CET and assertion
profile. Register clearing covers used caller-saved registers at surviving
function exits and preserves ABI return registers. It gives no full
stack, heap or compiler-copy erasure guarantee.

## Verify conversion and the final link together

| Record | What it establishes |
| --- | --- |
| `full-lto/conversion.json` | Complete conversion, actual tool commands, input/output hashes and preservation checks. Temporary progress is retained separately. A failed or interrupted conversion leaves no current completion record. |
| `full-lto.json` | Fresh optimized regular-LTO IR and the matching unstripped binary. The IR must contain native `malloc` and Rust `irralloc_malloc` definitions. |
| `build-complete.json` | Build inspections and any production stripping completed. The native verifier separately compares allocated ELF sections. |

Link preparation removes the prior binary, saved IR and inspection files.
It creates an anchor using filesystem timestamps. The new module and binary
must both be at or after it. Saved IR can precede the binary within the same
link. Timestamps and recorded hashes bind the observations to the current
run, assuming trusted tools. Timeouts retain partial output. The verifier
compares the actual binary and linked archive with the records.
[Completion regression checks](../tests/full_lto_record_check.py) ·
[Conversion invariant checks](../tests/full_lto_invariants_check.py)

Compiler-warning fixtures can later rebuild Cargo's original archive.
Evidence export checks the saved input members under `full-lto/inputs`,
the converted members and the archive actually linked. A later observation
of Cargo's archive hash remains separately identified.

## Run the independent CFI controls

The matrix includes valid mixed Rust/native callbacks in both directions,
incompatible-call checks, converted full-LTO and deferred ThinLTO positive
controls, and Rust-only fat-LTO and integer-normalization controls. It also
uses the converted production library for ordinary allocation, C++ callback,
exception and FILE-cancellation fixtures.

```sh
python3 tests/rust_cfi_check.py --build-dir build-production
```

The focused Rust fixture emits a deferred caller object against the completed
build's instrumented sysroot, converts it and relinks the recorded allocator
inputs with a fixture-only export map. Correctly declared calls establish the
test targets. The native client is PIE and builds without CFI. The test
requires the Rust type test before lowering, a dominating conditional trap
on the surviving indirect call in final IR, and matching machine code.
A control without retained targets must be rejected. The production DSO
hash remains unchanged.

The completed `rust-cfi-results.json` describes caller-side CFI. It provides
no requirement for a type-hash prefix at every entry. Production and default-UB
matrix profiles require terminal records when probes are enabled. Use
functional checks alongside binary inspection for copy, zeroing and
volatile erasure, and representative workloads for performance.
[Build and recorded evidence](BUILD.md) · [Verification](VERIFICATION.md)
