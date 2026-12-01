# Deferred Rust bitcode in the full-LTO link

Full link-time optimization (LTO) lets the final compiler optimize the Rust
core and native adapters together. The release driver combines their intermediate
representation (IR) in one Clang/LLD module. LLVM bitcode is the serialized form
of that IR. Control-flow integrity (CFI) checks need the native callback targets
visible when indirect calls are lowered to machine code. Rust still uses `-C lto=off -C linker-plugin-lto`: its own
Rust-only LTO pass must not lower CFI before native callback targets are visible.
Native inputs retain `-flto=full`. No sanitizer, warning, overflow, CET, CFI
normalization or standard-library assertion setting is relaxed.

## Conversion

`full_lto.py` writes a separate archive; Cargo's original archive is unchanged.
Every Rust archive member must be deferred LLVM bitcode. Unexpected native code,
duplicate/path-bearing member names, missing units or metadata changes reject
the conversion. The member order is retained in the deterministic output archive.
Dependencies, rebuilt core and compiler_builtins are included, not just the root
crate.

Rust's CFI-enabled bitcode contains multiple split units. A direct single-module
`opt` invocation rejects it. The converter extracts every unit with
llvm-modextract and recombines them with llvm-link before processing it.
Defined-object type attachments from the input units must survive recombination.
Every input unit's module flags must remain represented after joining. Protection
calls are checked per defined function, excluding intrinsic declarations. ODR
duplicates use the maximum required count for each function/intrinsic rather
than summing implementations that coalesce. A join that drops a required guard
is rejected. Up to eight units are accepted; a ninth is rejected explicitly.

The recombined module still contains `!cfi.functions`, a routing registry
emitted for the split ThinLTO path. It can occur in just one input unit; it is
not necessarily a list of duplicated operands. Leaving it in the full-LTO module
creates references to undefined `.cfi` targets. The converter removes only that
named registry after checking that each entry's types remain attached to the
named IR owner. Unrepresented routing types reject conversion. Entry and unique
entry counts are recorded. Function/global `!type` attachments remain authoritative. It
checks their identities and offsets before and after the rewrite, along with
module protection flags and type-test/checked-load/trap intrinsic counts.
No executable IR is edited by that registry removal.

After registry cleanup, the converter uses LLVM's `forceattrs` pass to attach
`"zero-call-used-regs"="used"` to every Rust function definition, including
dependency and rebuilt-sysroot definitions. Intrinsic and external declarations
are excluded. The LLVM backend selects used caller-saved registers and emits
ABI-aware clearing at function exits; return registers remain available for
results. The converter checks the attribute on every output definition before
accepting its rebuilt summary, and records the covered definition count.
The release driver also requires the attribute on every definition in the
final optimized LTO module; native compilation already uses
`-fzero-call-used-regs=used`. Missing or weakened policies reject the build.
LLVM-generated naked CFI jump tables are counted separately after checking
their fixed jump-only assembly form; they have no return epilogue to clear.
This policy does not erase stack/heap data or instrument external libraries,
and does not establish complete secret erasure. Functions removed by inlining
have no independent machine-code exit to clear.

The final serialization uses:

```sh
opt -passes=no-op-module --thinlto-bc=false --module-summary=true \
    --thinlto-split-lto-unit=true zeroed.bc -o member.o
```

A regular full-LTO summary is required. Omitting it triggers LLD's split-unit
consistency rejection with the CFI-instrumented inputs. The summary is rebuilt
from the recombined module; the converter does not just relabel a ThinLTO flag.
The tools are all pinned to LLVM 23.1.6. These details are toolchain-specific,
not a claim of compatibility with arbitrary future LLVM bitcode formats.
`llvm-bcanalyzer` checks the resulting summary's split-unit flag (bit 3), not
just the serialization command. LLVM's generic empty summary is accepted only
for a module without global values. Actual pinned Rust units carry
`ThinLTO=0`; an unexpected `ThinLTO=1` is rejected rather than relabeled.

## Verification and records

Each build retains `full-lto/conversion.json`, containing input/output archive
and member hashes, extracted unit counts, metadata-preservation checks and
actual tool commands. Running conversions write `conversion-progress.json`;
`conversion.json` is published only after the complete archive has been checked,
then read back before the converter returns. A new conversion removes any stale
completion record. Interrupted conversions and failed restarts are covered by
`tests/full_lto_record_check.py`. A failed conversion has no current completed
report; progress is retained separately.
Timed-out commands retain their partial output and have no successful completion
record. Metadata reference expansion leaves quoted strings intact.
`full-lto.json` records the merged optimized IR and the unstripped linked DSO.
Before every inspected final link, `prepare_link` removes its old binary,
optimized IR and inspection files. A new anchor file samples the filesystem's
own timestamp clock and granularity. The inspector requires the new binary and
module to exist with timestamps at or after that anchor, without comparing file
times to a higher-resolution wall-clock sample. The IR may precede the
binary within the same link; it is not required to be newer than the binary.
This prevents a successful link without fresh saved IR from borrowing an older
module. Timestamps, source/archive identities and binary/module hashes are
recorded together; trusted tool execution remains an assumption.
Production stripping is checked separately by comparing loaded ELF sections.
Build completion requires regular final-LTO IR containing both native `malloc`
and Rust `irralloc_malloc` definitions. The native verifier checks these records
and hashes against its actual binary and converted archive.

Compiler-warning fixtures can subsequently rebuild Cargo's original archive in
place. The export checks the preserved input members in `full-lto/inputs` and
converted members against their recorded hashes, together with the archive that
was actually linked. It records the later Cargo archive hash separately; that
observation does not replace the conversion's build-time input identity.

The independent CFI probes include converted full-LTO and original deferred
ThinLTO positive controls, plus Rust-only fat-LTO and integer-normalization
negative controls. Valid Rust/native callbacks must succeed in both directions;
incompatible calls must trap. Ordinary C++ exceptions, external new_handler
callbacks, FILE cancellation, allocation lifetimes and the remaining native
contracts use the actual converted allocator library in their normal suites.
Test-only version, CFI and UB archives use the same conversion.

`tests/rust_cfi_dispatch.rs` separately exercises a Rust caller in a test-only
allocator DSO. It emits only its own deferred object against the completed
build's instrumented sysroot, converts that object through the release pipeline,
and relinks the recorded allocator inputs with a fixture-only export map.
Neither `src/` nor the production native export map is modified.

Two address-taken Rust callbacks with the same signature must return 42 and 44;
an address-taken floating-point callback must trap when passed through the
incompatible signature. The native client first calls every target through its
correct declaration, and is compiled without CFI so it cannot supply the expected
indirect-call trap. The runner requires a Rust `llvm.type.test` before lowering,
then a conditional trap guard dominating a surviving indirect call in final IR.
It retains the corresponding machine-code disassembly. A separate no-targets
control must reject a callback whose address was not retained inside the DSO.
This prevents an unconditional trap from satisfying the positive test.

The native client is explicitly PIE so callback addresses identify the DSO's
entries. Non-PIE executable PLT stubs are outside that DSO's closed-world target
set. The fixture retains the corresponding source, compiler and binary identity.

These checks concern caller-side CFI, not a mandatory type-hash prefix at every
Rust function entry. All fixture exports are confined to the test-only DSO.
The input production DSO's hash must remain unchanged. The matrix requires
terminal-complete results for production and default-UB whenever those profiles
are selected with probes enabled.

Full LTO can change inlining and code size. Check the final binary for the
expected copy, zeroing and volatile erasure operations alongside functional
validation. Use representative workloads for performance comparisons.

Complete conversion, source, binary and terminal-report checks are required
together. A passing native report does not replace missing conversion records.
