---
name: rust-development
description: Implement, debug and review Rust libraries, applications and systems code. Use for ownership, error handling, arithmetic, unsafe code, FFI, concurrency, Cargo validation and measured optimization. Preserve repository contracts and verify version-sensitive claims against matching local documentation and compiler output.
---

# Rust development

Read the repository instructions first. Preserve its build, safety, license
and validation requirements. This guide can be reused with the applicable
toolchain and policy of another repository. `agents/openai.yaml` is optional
display metadata.

## Establish the contract

1. Inspect the working tree, applicable instructions, manifests, lockfiles,
   toolchain or minimum supported Rust version, targets, features, build
   scripts and relevant tests. Preserve unrelated edits and the public API,
   ABI, portability and observed behavior within the requested scope.
2. Read matching local official documentation before changing Rust code.
   Use the standard library or `core`/`alloc` API docs, the Reference and
   the pinned dependency API or source. Consult the Nomicon for unsafe and
   FFI guidance. Reuse existing docs. Fetch only within authorization, or
   inspect build scripts and generate matching docs with the approved
   offline graph if needed. A typical command is
   `cargo doc --frozen --package <affected-package> --no-deps`.
3. Use the smallest change that satisfies the contract. Bound conclusions
   where a required implementation or toolchain fact is unavailable.
   Documented language rules continue to apply to compiler observations.

## Write predictable ownership and failure paths

- Borrow with `&str`, `&[T]` or `&T` when the caller can keep ownership.
  Keep owned data where it must survive callbacks, tasks or retained state.
  Distinguish shared-handle clones from copying contents. Trace
  initialization, destruction and resize through success, failure and
  thread transfer.
- Represent absence with `Option` and recoverable failure with `Result`.
  Preserve error context without leaking secrets. Use `?` where
  propagation preserves the contract. Handle fallible external input and
  exhaustion explicitly. Reserve fail-fast behavior for justified
  invariants or deliberate controls within ABI and project policy.
  Preserve a required abort boundary.
- Before indexing or constructing a reference, establish the extent,
  conversion, alignment, initialization, identity and ownership the
  operation needs. Use checked, saturating or wrapping arithmetic according
  to the required behavior. Use ordinary arithmetic with justified bounds.
  A permitted unaligned raw-pointer operation still carries its own validity
  contract. Numeric address checks do not establish provenance, liveness
  or aliasing.

## Define unsafe and FFI boundaries

Use safe Rust for any operation it can express. If a required operation
needs unsafe, explain why, keep the block local, add a `// SAFETY:`
justification and document caller obligations under `# Safety` on
affected interfaces. Consider bounds, alignment, initialization, validity,
aliasing, lifetime, synchronization and failure paths. Performance,
borrowing friction and passing tests do not justify unsafe on their own.
Use safe upstream APIs where practical. Review new upstream unsafe code
for actual necessity and document the obligations.

Check native signatures, calling convention, layout, buffer extents,
ownership, callbacks and reentry. Define what may happen on cancellation,
exceptions, thread exit or nonlocal jumps. Prevent prohibited control transfer
across Rust frames. Release locks and metadata access before permitted
callbacks, and confine instrumentation exemptions to the required edge.
Verify allocation-size, alignment and dependent-bound annotations on zero,
overflow and allocation failure. Exercise instrumented consumers separately.

Compare OS selectors and layouts with the target UAPI. Track actual error
and permission changes, and inherited state across fork. Report header
conformance, shim responses and live runtime observations with their own scope.

## Preserve concurrency and dependency policy

Keep lock order and each ownership transition consistent. Explain publication,
memory order, reclamation and fork behavior for custom atomic protocols.
Prefer established safe primitives. Bound task and channel growth under
external input. Move blocking I/O and substantial CPU work out of an async
executor. Avoid ordinary mutex guards across `.await`. When an async guard
must span suspension, check ordering and cancellation.

Keep pinned revisions, original history, notices and license terms. Compare
the old and proposed upstream files and identify what enters the resolved
features and active backends. Use reviewed permissive terms under the project's
license policy, with MIT preferred where eligible. Resolve unknown terms and
excluded disclosure obligations before import. Use maintained cryptographic
libraries. Do not add a hand-rolled primitive or construction, or imply an
unverified audit or distribution clearance.

Regenerate affected lockfiles under the required network policy. Check paths,
versions and active features with Cargo metadata. Verify maintained vendor
patches and imported trees exactly. Leave vendor sources out of broad
formatting and project-owned lint policy.

## Verify the actual output

Select the repository's tests for the changed behavior and supported profiles.
Use targeted regression coverage for meaningful edge or failure paths. For
prose edits check the claims and commands. Example commands for a compatible
Cargo workspace:

```sh
cargo fmt --package <owned-package> --check
cargo clippy --offline --locked --package <owned-package> --all-targets --no-deps -- -D warnings
cargo test --offline --locked --package <owned-package>
```

Resolve the placeholders before execution. Use the required release and test
profiles, lints and compiler hardening. Mixed-language builds need checks on
their final artifact and applicable C++ libraries. Run Miri, sanitizers or
other verifiers only within the user's authorized scope. Keep required
diagnostics on. Capture terminal results and tool, input, config and binary
provenance. An interrupted prefix or a modeled branch has limited coverage.

For optimization, compare representative workloads under matched tools and
configuration. Report actual variation and measured outcomes. Use baseline
CPU for distribution unless deployment calls for a specific target.
Retain required full LTO. Avoid replacing synchronization, allocators or
data structures without evidence.

For erasure, identify the required byte extent and inspect optimized code
under the release profile. Choose a documented guaranteed-erasure mechanism
where the contract requires it. Ordinary dead stores can disappear, and an
erasure primitive can leave registers, spills and implicit copies. Report
confidentiality, spatial checks and lifetime as separate properties.

Summarize observable behavior, verified evidence and remaining obligations.
Use the repository's explicit signing, sign-off and attribution rules.
Publish only the authorized changes.
