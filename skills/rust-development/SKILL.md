---
name: rust-development
description: Implement, debug and review Rust libraries, applications and systems code. Use for ownership, error handling, arithmetic, unsafe code, FFI, concurrency, Cargo checks and measured optimization. Preserve repository contracts and verify version-sensitive claims against local official documentation and actual compiler output.
---

# Rust development

Make Rust changes that preserve documented behavior and have reviewable evidence.
Use these eight rules for implementation and review. Treat design preferences as
heuristics; keep safety contracts, explicit task requirements and stricter
repository policies mandatory. Never weaken a project rule because this guide
offers a more permissive example.

This document is self-contained and may be copied into another repository as
`skills/rust-development/SKILL.md`. Read that repository's instructions first;
do not assume its toolchain, runtime, licenses or validation policy match another
project. The optional `agents/openai.yaml` supplies display metadata only.

## 1. Establish the project and documentation

Inspect the actual checkout, working tree, applicable instructions, manifests,
lockfiles, toolchain/MSRV, features, target, build scripts and relevant tests.
Preserve unrelated edits, public API, ABI, observable behavior and portability
unless the task authorizes a change. Choose the smallest change that addresses
the concrete problem; avoid dependencies, global flags and speculative refactors
introduced solely for style.

Before changing Rust code, obtain and read the relevant official documentation
locally: the matching standard library or `core`/`alloc` API docs, the Reference,
the Nomicon for unsafe/FFI questions, and documentation or pinned source for
affected dependencies. Reuse already downloaded documentation. Download missing
docs only within authorized network access; alternatively generate dependency
docs with the approved toolchain and offline graph after inspecting build
scripts. `cargo doc --frozen --package <affected-package> --no-deps` is an example,
not a universal build command. Do not install tools or fetch dependencies implicitly.

Use the Reference and API contracts for language/library requirements; use the
Nomicon as explanatory guidance. Check the actual version and target when they
affect a claim. If a required fact remains unavailable, identify that fact and
bound the change or conclusion instead of guessing. Evidence of compiler behavior
does not override the documented language contract.

## 2. Choose ownership deliberately

Consider `&str`, `&[T]` and `&T` for borrowed inputs. Avoid unnecessary allocation
and copying without contorting lifetimes or removing ownership needed by tasks,
callbacks or retained state. Distinguish shared-handle clones from payload copies.
Preserve initialization, destruction and allocation-lifetime contracts through
resize, failure and cross-thread transfer. Bounds safety alone does not establish
that an allocation is still alive.

## 3. Represent expected failure explicitly

Use `Result` for recoverable failure, `Option` for absence and `?` where propagation
preserves the contract. Retain useful error context without exposing secrets.
Avoid `unwrap`, `expect` and panics for fallible external input, I/O or resource
exhaustion. An explained, proven internal invariant or deliberate fail-fast test
may justify a panic only where project policy and the ABI allow it. Preserve a
required abort/fatal path rather than introducing unwinding or recovering from
corrupted allocator state. Never silently convert an error into a success value.

## 4. Validate boundaries, geometry and arithmetic

Validate foreign input before constructing references or indexing metadata.
Check extents, address/size conversions, alignment, initialization and ownership
at the boundary that relies on them. Use constrained types where they prevent
invalid states. Choose checked, saturating or wrapping arithmetic according to
the contract; retain ordinary arithmetic only with a justified bound and the
required overflow policy. Do not add unchecked indexing to avoid a bounds check.

Keep alignment obligations even on hardware that tolerates unaligned accesses.
An explicitly unaligned raw-pointer operation can be valid under its own API
contract; creating an unaligned Rust reference is not made valid by that hardware.
Validate pointer provenance, liveness and aliasing separately from address ranges.

## 5. Require a reason and contract for unsafe operations

Use safe Rust whenever it can satisfy the required operation. Never introduce
unsafe solely for performance, to suppress a diagnostic or to bypass borrowing.
For unavoidable unsafe, state why safe alternatives cannot perform the operation,
keep the scope local, add `// SAFETY:` justifications and provide `# Safety`
caller obligations for unsafe functions and relevant unsafe interfaces/traits.
Trace bounds, alignment, validity, initialization, aliasing, lifetime,
synchronization and failure paths. A comment or passing test is not proof.

Prefer safe dependency APIs and review their active implementation, features and
unsafe obligations. Do not silently accept new upstream unsafe code; justify why
the required operation cannot be provided safely or choose a maintained safe
alternative. Never implement cryptographic primitives or invent constructions;
use reviewed integration of maintained upstream libraries without claiming an
unverified current audit status. Apply the dependency license policy, prefer MIT
and permitted permissive alternatives, and exclude new bundled dependencies with
source-disclosure terms. Resolve unknown terms before import. Preserve pins,
licenses, notices and required history; document maintained vendor changes and
verify exact imported trees. Do not infer distribution clearance from a manifest.

## 6. Define concurrency and foreign-call behavior

Preserve lock order and ownership serialization. Justify custom atomic protocols,
including publication, ordering, reclamation and fork behavior; prefer established
safe primitives where they satisfy the operation. Bound task and channel growth
when inputs can drive it. Keep blocking I/O and substantial CPU work off an async
executor; use a suitable blocking facility or bounded CPU pool. Avoid ordinary
mutex guards across `.await`; evaluate ordering and cancellation even when an
async mutex intentionally spans an await.

For FFI, check signatures, calling conventions, layouts, buffers, callbacks,
reentry and allocation ownership. Define cancellation, exceptions, thread exit
and nonlocal-jump behavior. Do not allow unwinding or other control transfers
across Rust frames whose contract forbids them. Release allocator locks and
metadata access before permitted external callbacks. Keep any instrumentation
exemption specific to a justified boundary.

## 7. Verify the changed behavior under the supported configurations

Run the repository's documented checks and relevant fixtures. Add regression
coverage for meaningful behavior changes, including failure and boundary cases;
avoid tests that merely restate implementation or add work for a prose-only edit.
Adapt commands to the actual workspace rather than pasting a universal command:

```sh
cargo fmt --package <owned-package> --check
cargo clippy --offline --locked --package <owned-package> --all-targets --no-deps -- -D warnings
cargo test --offline --locked --package <owned-package>
```

Retain all mandated lint groups, warning policies, compiler hardening and complete
native matrices. Format and lint owned code without rewriting vendor trees.
Keep production and debug/UB-instrumented profiles separate. Exercise required
feature/target combinations and both supported C++ libraries for relevant FFI
changes. A Cargo-only build may not validate the shipped mixed-language artifact.

Use Miri, sanitizers or other checkers only when authorized and applicable; an
explicit prohibition remains in force. Do not disable checks to hide a failure.
Accept reports only after their required terminal checks, retain source,
configuration, toolchain and binary provenance, and reject interrupted prefixes.
State what ran and what remains unvalidated. Tests cannot establish blanket
soundness, and compiler instrumentation cannot establish hardware enforcement.

## 8. Measure optimization and inspect security-sensitive output

Benchmark representative workloads before and after performance changes. State
the workload, configuration, variability and limits; do not invent speed ratios
or infer allocator speed from unrelated compiler probes. Preserve required
full-LTO and release flags. Do not select `target-cpu=native` for distributed
binaries without a deployment requirement. Avoid speculative replacement of
locks, hashers, allocators or data structures.

For security-sensitive erasure, identify the required byte extent and inspect
optimized output under the actual release/LTO settings. Use an appropriate
guaranteed-erasure mechanism or justified existing primitive; ordinary dead-store
zeroing can disappear. An erasure primitive does not replace required copying
and does not by itself erase every register, spill or implicit compiler copy.
Keep confidentiality, spatial integrity and lifetime guarantees distinct.

## Record the result

Explain the concrete behavior, relevant evidence, assumptions and unresolved
obligations in plain language. Keep documentation and commit messages consistent
with the final implementation; omit conversational instructions and unsupported
claims about safety, performance, licensing or deployment. Sign, sign off and
attribute commits as the repository requires, using only supplied attribution
values. Publish only within the task's authorization.
