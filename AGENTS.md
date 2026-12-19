# Work on irralloc

irralloc uses a Rust allocation core and native C/C++ adapters on x86-64
Linux ELF LP64 with 4096-byte pages. These instructions cover project-owned
code and documentation. Check the working tree, preserve unrelated edits
and trace claims to source and reproducible evidence.

| Change area | Start here |
| --- | --- |
| Allocation, ownership and geometry | `src/lib.rs`, `src/slab.rs`, `src/slot_bitmap.rs`, `src/large.rs` |
| Types, counts and process policy | `src/types.rs`, `src/access_policy.rs`, `src/references.rs`, `src/free_policy.rs`, `src/runtime.rs`, `src/interop.rs` |
| Mapping, initialization and fork | `src/os.rs`, `src/state.rs`, `src/bootstrap.rs`, `src/lock.rs`, `src/futex.rs` |
| Isolation and samples | `src/isolation.rs`, `src/sampling.rs` |
| ABI and native adapters | `include/irralloc.h`, `native/abi.c`, `native/new.cpp`, `native/exports.map` |
| Build and compiler policy | `build.py`, `build.rs`, `hardening.py`, `core_sysroot.py`, `rustc_policy.py` |
| Verification | `verify.py`, `tests/`, `packaging/check.py` and `.github/workflows/` |

Read the [build guide](docs/BUILD.md) before building. Use the
[Rust development guide](skills/rust-development/SKILL.md) for implementation
and review while retaining this repository's stricter rules.
[Allocation contracts](docs/CONTRACT.md) · [Reference lifetimes](docs/REFERENCE_COUNTS.md) ·
[Process policies](docs/RUNTIME_POLICY.md)

## Make the behavior visible in the code

- Name values for their role and unit. Use the established ABI names for
  syscall selectors, flags and errors, with constants of the required width.
  Give distinct states explicit names when a Boolean, sentinel or packed value
  would otherwise require a comment to decode it.
- Keep validation, the operation and its error handling close together.
  Make success, recoverable failure and fatal conditions readable at the
  caller. Prefer a clear early return for an exceptional path when it preserves
  the order of validation and side effects.
- Group related operations by responsibility. Extract a helper when it gives
  a meaningful name to a complete step or keeps a repeated boundary consistent.
  Keep simple control flow at the call site. Preserve comments that record
  intent, safety assumptions and platform exceptions, and revise their wording
  when the code makes part of the explanation explicit.
- Review a behavior-preserving diff against the original paths. Check syscall
  order and operand widths, retries, errno, diagnostics, pointer provenance,
  and the order of locks, fences and publication. Keep pointer validity and
  ownership reasons adjacent to unsafe blocks. Record which relevant success
  and error paths the selected checks actually exercise.

## Preserve allocation invariants

- Trace allocation, in-place and moving resize, failed replacement, retirement,
  reclamation and fork on affected paths. Keep public declarations, Rust FFI,
  native adapters and exports consistent. Extend the ABI only with explicit
  task authorization. Validate same-class returns before returning the pointer.
- Preserve checked geometry, ownership serialization, lock order and sharded
  resize/fork admission. Performance work keeps ownership, type checks,
  canaries, protection and quarantine intact. Make performance claims for
  measured, specified workloads.
- Keep manual extra references separate from the original owner, starting at
  zero. Compiler-counted allocations start at one owning reference.
  Lifetime-assured records use immutable uncounted ownership and reject all
  allocator reference operations. In-place resize preserves the old model,
  and failed replacement preserves the owner. Default retirement retains live
  contents until the last decrement. Destructive retirement and counted
  unsafe allowances are explicit exceptions. Internal moving-resize retirement
  follows the ordinary ownership policy even if explicit free has allowances.
- Ignore unmanaged reference inputs before reading descriptor storage.
  Resolve managed interiors to their containing allocation. Underflow warns
  without wrapping or reclaiming. Warnings-as-errors is fatal and overrides
  mismatch tolerance. Entry-version mismatch, overflow and tracked
  allowance-revoke underflow remain fatal. Strict reference checking uses
  `strict_free || strict_realloc || strict_refcount`.
- Preserve explicit, directed, permanent and nontransitive alias registrations.
  They relax identity checks while placement, entry version and original
  claims remain independent. A known identity, its entry version and a
  complete stored process-family policy must survive the documented forks.
- Assign each slab or sampled page permanently to one type/entry record.
  Empty slabs, shared arenas and exhausted metadata/storage retain this
  invariant. Keep generic and typed-unknown storage separate. Private-region
  selection is an additional address boundary. Privileged addresses are
  never reused. Full guarded pools fall back silently to matching typed slabs.
  Capacity exhaustion returns `ENOMEM` and a thread-local reason.
- Preserve ordinary protection failure behavior. Opportunistic MPK can fall
  back to `mprotect`. Enforced MPK requires a working key and protection.
  Required memfd seals retain the ordinary fatal contract and the specific
  diagnosed [gVisor exceptions](docs/GVISOR.md).
- Compiler assurances are independent caller claims bound to one exact
  type/entry record before its first allocation route. Preserve atomic
  registration, immutable selection, alias independence, resize and held
  references and fork snapshots. Only complete claims select the direct
  active-canary lottery. Lifetime plus coverage selects the
  write-after-free zero-scan lottery. Coverage requires known typed
  operations and queries. Privileged `TRUSTED_OPT_OUT` restores eligible
  diagnostics and preserves the lifetime and typing contracts. Keep
  inactive and adjacent checks, mandatory zeroing, quarantine and allocator
  integrity. [Assurance contracts](docs/TRUSTED_ACCESS.md)

Use unsafe only for a required operation that safe Rust cannot express.
Do not add it for speed or unchecked indexing. Give each necessary operation
a local reason and proof of bounds, alignment, validity, lifetime, aliasing
and synchronization. New or changed unsafe entry points also need a
`# Safety` contract with caller obligations. Foreign callers still provide
valid lifetime and synchronization. Numeric bounds and compiler or hardware
checks are separate facts. [Unsafe boundaries](docs/UNSAFE.md)

## Maintain dependencies and source evidence

Pin the SHA-256 of every downloaded detached signature and armored public key,
including `.asc` and `.sig` files. Verify those bytes against the pin before
passing the file to GnuPG. Verify the signed payload with the pinned upstream
signing key.

Apply the [license policy](docs/LICENSING.md) before importing or updating
native, Rust, build-time or bundled source. Prefer MIT and reviewed permitted
terms. Review unknown or custom terms and sources with disclosure
requirements before import. Preserve applicable license files and notices.

Use maintained upstream cryptographic libraries. Keep project-owned
integration to input encoding and upstream API use. New primitive
implementations or constructions require an explicit documented change
request. The XOR canary option is linear. The selected-source SipHash
adaptation is `no_std` and forbids unsafe. Before changing it, read its
`AGENTS.md`, `UPSTREAM.md` and recorded pin. Compare the selected upstream
source and record the local safe-decoding, formatting and erasure delta,
hashes and independent results. This is the documented exception to
complete subtree import.

Retain complete upstream subtree history and sibling sources, including
original authorship, signatures and licenses. Keep broad formatting and
linting confined to owned code. Preserve the directly applied software-only
ChaCha20 patch, removal of its x86 cpufeatures dependency, the corresponding
Poly1305 software requirement and the maintained strength_reduce arithmetic.
Maintain no detached patch file for the direct source patches. Regenerate
affected frozen root, primitive and Miri lockfiles offline. Verify local
graphs, missing-software-flag rejection and primitive oracles.

Record exact imports and maintained commit hashes, affected files and reasons
in `vendor/PROVENANCE.json` and `vendor/PATCHES.md`. Compare imported trees with
the ledger and sign and sign off maintained patch commits. Retain comparison
records in `internal/restricted-history`. [Frozen graph](docs/DEPENDENCIES.md)

For defensive source review, use the vendored
[security-audit guidance](vendor/security-audit-skill/skills/security-audit/SKILL.md)
with its memory-safety and supply-chain companions where applicable. It is
review tooling outside the allocator graph. Its [ledger](vendor/SECURITY_AUDIT_SKILL.json)
tracks the preserved source and maintained changes. The local operating-policy
patch allows authorized root, networked and unsandboxed execution under
operator-managed host security. Respect actual task authorization, enforced
platform restrictions and offline policies. Reviewers and sub-agents are
optional. Record the review mode, source evidence and observed coverage.
Keep network use within the task's authorization.

## Validate the affected claim

Before tests, ask whether the user wants local execution or CI unless the
choice is already explicit. Retain their selected scope. For CI validation,
push the authorized signed change and inspect the applicable workflow results,
including both Miri jobs when required. Documentation-only changes require
link, command and factual review without an allocator suite solely for prose.

Use Clang/LLVM 23.1.8 and Rust/Cargo 1.100.1 with matching Clippy, Rustfmt
and rust-src. Select those tools on PATH and unset unrelated `CONFIG_*`
and Rust flag variables. Complete each build before running its verifier.

```sh
BUILD_DIR=build-production python3 build.py
python3 verify.py --build-dir build-production
CONFIG_RUST_UB_CHECKS=true BUILD_DIR=build-ub python3 build.py
python3 verify.py --build-dir build-ub
```

The combined-LTO driver is the release route. Production Rust panics abort
and UB/debug checks are off. Test profiles enable that instrumentation
with optimization retained. Every C++ compile gets libstdc++ assertions
and libc++ FAST in production or DEBUG in test builds. Keep ABI-changing
libstdc++ debug containers disabled. Preserve CFI integer normalization,
CET, overflow checks and native sanitizer traps.

Deny all five owned Clippy groups with `--no-deps -D warnings`. Use native
`-Weverything/-Werror` and specific reasons for any new allowances. Format
owned Rust with the root package, primitive manifest and standalone Rustfmt
commands in the build guide. The root clang-format policy excludes vendor.

Apply the shared [rustc lint policy](rust_lint_policy.py) to crate roots in
`src/` and `tests/`. Keep Cargo, standalone fixture, sanitizer and proof
commands on that policy. Scope exceptions to the item and explain the
constraint it protects. When changing the lint list, use the pinned compiler
to compile each affected test target through its normal entry point. Include
standalone drivers outside the production verifier. Confirm the expected
diagnostic for each compiler control that is designed to fail.

Implementation changes need relevant fixtures and the full matrix unless the
user explicitly waives it. The nineteen profiles and independent LTO/CFI
checks are in `tests/matrix.py`. Include compatibility checks for ordinary,
tolerant, warnings-as-errors and zero-on-allocation profiles. Use dedicated
tiny-pool drivers. Run both supported C++ standard libraries for assertion
or exception changes. Enforced MPK rejection on unsupported hardware
establishes startup behavior and applicable focused checks. All profiles
run the gVisor syscall shim, including disabled compatibility and enforced
MPK rejection. The shim models responses on Linux.

For arithmetic, bitmap, bookkeeping, type metadata, access or
bootstrap/resize-admission changes, run the relevant Kani proofs.
Use Loom for claim registration, reference reclamation, process options,
mutex handoff, fork locking or resize admission. Retain toolchain provenance,
proof variants, bounds, assumptions and actual results. Keep verifier
dependencies out of the frozen allocator graph.
[Kani and Loom commands](docs/VERIFICATION.md#rust-verification-with-kani-and-loom)

Heavy Kani harnesses, including archived resource-limit replays, stay out
of CI, default matrices and routine checks. Before running one, give
estimated RAM, temporary disk and runtime, including unknowns, and get
approval for that exact harness. General local validation does not
authorize it. When implementing one, update these instructions, the agent
entry points and the verification guide before publication.

Use nightly-2026-12-19 for the Miri harness and exporter.
Run both Stacked Borrows and Tree Borrows, including implicit writes in
Tree Borrows, strict provenance, symbolic alignment, recursive validation,
full error backtraces, maximum preemption and multiple seeds. Keep aliasing,
alignment, data-race, weak-memory and leak checks active. Expected UB
controls must be rejected. Keep trace checks distinct from the multi-seed
corpus and record flags, hashes, seeds, logs and results. Retain the user's
requested execution order. Otherwise workflows run independently.
[Miri interpreter](docs/MIRI.md)

Miri models OS/state/futex operations around real bookkeeping. Native DSO,
kernel, partial-unmap, hardware and C++ claims need applicable native
evidence. Fix genuine findings and validate affected native paths in the
selected scope. Toolchain std-vendor components stay outside the allocator
graph.

## Document and publish

Apply the constraints in the
[sales-agent repository](https://github.com/Irrevia-Studios/sales-agent.git)
to all irralloc-owned documentation, including internal and restricted
materials. Consult the guidance through authorized access. The sales-agent
repository's contents are confidential and proprietary. Keep them outside this
project and never commit them to irralloc, including in commit messages,
vendored files, or restricted history.

Explain current behavior, limits and prerequisites in complete, direct
sentences. Give the purpose and a definition before detailed mechanisms
where needed. Keep commands runnable and links valid. Avoid conversational
history, personal contact details and unsupported security or performance
claims. Preserve license and copyright notices. Use third-party marks to
identify the applicable software or interface. Preserve literal interface
names and upstream attribution. Follow the [trademark notice](trademarks.md)
in source, prose and commit messages.

Keep current contracts and fixtures with the source. Retain results, defects,
remediation, benchmarks, dated import evidence and superseded designs on
`internal/restricted-history`. Its `docs/ARCHIVE.md` indexes restricted
records. Retain command results, tool versions, source and binary hashes and
configuration. Run `tests/evidence_check.py` before native evidence export.
Keep generated files outside tracked source.

`AGENTS.md` is canonical. Keep `CLAUDE.md` and `GEMINI.md` as imports and
`.github/copilot-instructions.md` consistent with it. Retain exact case.
Add nested instructions only where local rules are necessary. Keep overrides
out of tracked source. [Agent entry points](docs/AGENT_CONFIGURATION.md)

Sign and sign off project-authored commits with the configured identity
(`git commit -S -s`). Private development commits also require this trailer:

```text
Assisted-by: <assistant> (<user-specified model>, <user-specified effort>[, <user-specified extra parameters>]), acting on behalf of <user-specified identity>
```

Use explicitly supplied values for represented identity, model, effort and
any extra parameters. Git configuration, account data, runtime metadata
and earlier trailers do not supply these values. If they are missing,
complete the authorized edits and checks and get the values before committing.

Keep related changes in separate commits. Use a work branch and push only
when authorized. Direct push to private `master` requires explicit user
authorization. For an authorized merge, push the signed and signed-off
work branch, sign and push its merge to `master`, verify remote `master`
and delete the work branch. Preserve newer remote work and the archive
branch. Follow existing workflow trigger, token and cache policies. Leave
workflow settings and billing unchanged.

Public releases require explicit approval and export the approved private
`master` tree without restricted refs or development history. Use the
maintainer's signature and sign-off, a subject of `v` plus the root
`Cargo.toml` version, and no other trailer.
