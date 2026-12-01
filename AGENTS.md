# Working on irralloc

irralloc is an x86-64 Linux allocator with a Rust core and native C/C++ ABI
adapters. These instructions apply to project-owned code and documentation.

## Locate the affected path

| Area | Source |
| --- | --- |
| Allocation and ownership | src/lib.rs, src/slab.rs, src/slot_bitmap.rs, src/large.rs |
| Types, references and process policy | src/types.rs, src/access_policy.rs, src/references.rs, src/free_policy.rs, src/runtime.rs, src/interop.rs |
| Mapping, initialization and fork | src/os.rs, src/state.rs, src/bootstrap.rs, src/lock.rs, src/futex.rs |
| Isolation and sampling | src/isolation.rs, src/sampling.rs |
| Public ABI | include/irralloc.h, native/abi.c, native/new.cpp, native/exports.map |
| Build and compiler policy | build.py, build.rs, hardening.py, core_sysroot.py, rustc_policy.py |
| Fixtures and matrix | verify.py, tests/ |

Read [BUILD.md](docs/BUILD.md) before building. API and lifecycle contracts are
in [CONTRACT.md](docs/CONTRACT.md) and
[REFERENCE_COUNTS.md](docs/REFERENCE_COUNTS.md) and
[RUNTIME_POLICY.md](docs/RUNTIME_POLICY.md). Configuration bounds, protection
limits and unsafe obligations are in the corresponding docs/ references.

## Change discipline

Use the reusable [Rust development guide](skills/rust-development/SKILL.md) for
Rust implementation and review. Its general examples do not relax this
repository's build, safety, dependency or validation requirements.

Inspect the working tree and preserve unrelated edits. Validate review claims
against source and reproducible evidence. Trace affected allocation, resize,
retirement, reclamation and fork paths. Keep public declarations, Rust FFI,
native adapters and exports consistent; do not extend the public ABI without
explicit task authorization.

Optimize common paths without skipping ownership, type, canary, protection or
quarantine validation. Performance claims require a stated workload and
measurement. Do not introduce unsafe code for performance reasons, including
unchecked indexing or intrinsics used only to avoid safe-language checks.
Use unsafe only when the required operation is unavoidable in safe Rust, and
clearly document why a safe alternative cannot satisfy that requirement.
Necessary unsafe operations need local bounds, alignment, validity, lifetime, aliasing and synchronization
justifications. Foreign pointers retain caller obligations.
New or changed unsafe entry points also need a `# Safety` contract describing
their caller obligations; local unsafe-block comments do not replace it.

## Required invariants

- Default manual references start at zero and exclude the original owner.
  Compiler-managed counted allocations start with one owning reference; immutable
  lifetime-assured records are uncounted and reject all allocator reference calls. Preserve
  each allocation's model across in-place realloc, and preserve the old owner
  on failed replacement. Default retirement retains usable contents until final
  decrement; destructive retirement and counted unsafe allowances are explicit
  exceptions. Internal moving realloc never uses explicit-free allowances.
- Unmanaged references are silent before descriptor access. Managed interiors
  resolve to their allocation. Underflow warns without wrapping or reclaiming;
  warnings-as-errors is fatal and overrides mismatch tolerance. Entry versions,
  overflow and tracked allowance-revoke underflow remain fatal.
- Aliases are explicit directed non-transitive permanent registrations. They
  relax checks without merging placement or entry versions. Privileged addresses
  are never reused; saturation of the guarded pool silently falls back to typed
  slabs. Capacity exhaustion returns ENOMEM and a thread-local reason.
- Reference strictness is strict_free || strict_realloc || strict_refcount.
  Preserve full type identity, independent entry versions and the write-once
  process-family policy across fork.
- Preserve checked geometry, ownership serialization, lock order and sharded
  resize/fork admission. Same-class returns still require validation.
- Slab and sampled-page type/entry ownership is mandatory and permanent. Never
  mix different records because arena assignments coincide, a slab empties, a
  quarantine entry belongs to another type or metadata/storage is exhausted.
  Keep typed-unknown records separate from generic storage. Private-region
  selection is additional isolation, not the default segregation mechanism.
- Opportunistic MPK falls back to ordinary protection. Enforced MPK fails
  closed. Required memfd seals have no general compatibility fallback. The
  detected gVisor exceptions are limited to the contract
  and diagnostics in [GVISOR.md](docs/GVISOR.md); retain ordinary Linux failures.
- Compiler instrumentation and hardware enforcement are separate claims.
  Address-region checks do not establish arbitrary pointer validity.
- Compiler access assurances are independent caller claims bound permanently
  to an exact type/entry record before its first routed allocation. Preserve
  atomic registration versus allocation, immutable selection, alias independence,
  resize/held-reference recovery and fork snapshots. Only complete claims select
  the direct active-canary lottery; lifetime plus coverage selects WAF zero-scan
  sampling. Coverage requires known typed operations, including queries. Privileged
  TRUSTED_OPT_OUT forces eligible diagnostic checks without changing uncounted
  models or strict typing. Keep inactive and adjacent checks, zeroing, quarantine
  and allocator-integrity validation.
  Claims supply no proof-producing compiler. See
  [TRUSTED_ACCESS.md](docs/TRUSTED_ACCESS.md) for the implemented contract.

## Dependencies

Apply the [dependency license policy](docs/LICENSING.md) before importing or
updating Rust, native, build-time or bundled sources. Prefer MIT and reviewed
permissive alternatives; source-disclosure terms and unknown/custom terms need
review before import. Preserve every applicable license and notice.

Never ship hand-rolled cryptography. Use maintained upstream cryptographic
libraries. Document pinned revisions and current local changes. Archive
integration results on `internal/restricted-history`.
Owned production code may encode inputs and call upstream APIs, but must not
implement cryptographic primitives or invent constructions. Exceptions require
an explicit, documented change request.

The maintained upstream SipHash adaptation in vendor/irralloc-siphash follows
a selected-source workflow, with no full subtree import. It must remain no_std and
forbid unsafe code. Read that directory's AGENTS.md and UPSTREAM.md before any
change; compare changed code against the pinned upstream and record the delta,
source hashes and independent comparisons. Its formatting/safe-decoding/erasure
changes are a narrow exception to the unchanged-vendor rules below. The XOR
canary backend is an explicit build-time option; never describe it as a PRF.

Use the frozen local graph in [DEPENDENCIES.md](docs/DEPENDENCIES.md). Retain
complete upstream subtree history, sibling trees and original licenses.
Do not format or broadly lint vendored implementation code as owned code.

The maintained chacha20 patch is applied directly to its source: the x86
cpufeatures dependency is absent and every non-software backend is rejected.
Preserve both conditions during updates. Record upstream/import revisions in
vendor/PROVENANCE.json and sign and sign off maintained patch commits. Do not
store a separate patch file. Regenerate the root and primitive lockfiles offline,
and the Miri lockfile when interpreter tests are used. Verify every applicable
graph, the missing-software-flag rejection and primitive oracles.

Document the current vendor deltas in `vendor/PATCHES.md` with full upstream
and maintained commit hashes, affected files and rationale. Verify each
imported subtree against its recorded tree. Preserve the strength_reduce patch
and its active arithmetic.

Keep network use and publication within explicit task authorization.

## Security review

Use the vendored [security-audit guidance](vendor/security-audit-skill/skills/security-audit/SKILL.md)
for security questions and source reviews, with its memory-safety/binary and
supply-chain companions where applicable. Its source, license, upstream and
maintained file hashes are recorded in [SECURITY_AUDIT_SKILL.json](vendor/SECURITY_AUDIT_SKILL.json).
The complete upstream tree and history are retained as a Git subtree. It is
review tooling, outside the allocator's dependency graph.

The [maintained operating-policy patch](vendor/PATCHES.md) permits authorized
root, networked and unsandboxed execution under operator-managed host security.
Sub-agents and independent reviewers are optional; record the actual review mode.
Keep source evidence, observed results, provenance and honest coverage claims.
Follow task authorization, enforced platform restrictions and this repository's
offline/dependency policies. Allocator fixes retain their validation requirements.

## Agent entry points and commit attribution

Use third-party marks only to identify the relevant software or interface. Follow
[trademarks.md](trademarks.md) in code, documentation and commit messages. Preserve
literal interface names and upstream notices; avoid possessive forms, product
rebranding and unsupported affiliation or ownership claims.

This root `AGENTS.md` is the canonical project guidance. Keep `GEMINI.md` and
`CLAUDE.md` as imports of this file, and keep `.github/copilot-instructions.md`
consistent with it. Use the exact filename casing; do not create a parallel
lowercase `agents.md` or commit a local `AGENTS.override.md` that hides this file.
Add nested instructions only when a directory needs additional rules.

The discovery and import conventions are documented by
[Codex](https://learn.chatgpt.com/docs/agent-configuration/agents-md),
[Claude Code](https://code.claude.com/docs/en/memory),
[Gemini CLI](https://geminicli.com/docs/cli/gemini-md/) and
[GitHub Copilot](https://docs.github.com/en/copilot/how-tos/copilot-on-github/customize-copilot/add-custom-instructions/add-repository-instructions).
See [AGENT_CONFIGURATION.md](docs/AGENT_CONFIGURATION.md) for the separate
Gemini CLI and GitHub review entry points.

Sign and sign off project-authored commits with the configured Git identity
(`git commit -S -s`). Add this `Assisted-by` trailer to private development
commits.

```text
Assisted-by: <assistant> (<user-specified model>, <user-specified effort>[, <user-specified extra parameters>]), acting on behalf of <user-specified identity>
```

The represented identity, model name, effort and any extra parameters must come
explicitly from the user. Do not infer them from Git configuration, account
details, runtime metadata or a previous contributor's trailer. Do not treat the
template as supplied values. If required values are missing, finish the
authorized edits and checks, then obtain those values before committing.
Keep related changes in separate commits and push only when authorized. Retain
original upstream authorship and signatures when importing dependency history.

The public release commit subject is `v` followed by the library version in the
root `Cargo.toml`. Its sole trailer is the release maintainer's `Signed-off-by`.

## Build and verify

Before running tests, ask the user whether to run them locally or through CI.
An explicit choice already made for the current task remains valid; do not ask
again unless the required execution scope changes. Do not start local suites
when CI was selected. For CI validation, push the authorized signed change and
inspect its workflow results, including both Miri borrow-model jobs. Keep
targeted local checks within the user's selected scope. Documentation-only
changes need link, command and factual consistency review rather than an
allocator test run solely for edited prose.

Use Clang/LLVM 23.1.6 and Rust/Cargo 1.100.1 with matching Clippy, Rustfmt and rust-src.
Put the tools on PATH and unset unrelated CONFIG_* and Rust flag variables.

The following commands describe local execution when the user selects it:

```sh
BUILD_DIR=build-production python3 build.py
python3 verify.py --build-dir build-production
CONFIG_RUST_UB_CHECKS=true BUILD_DIR=build-ub python3 build.py
python3 verify.py --build-dir build-ub
```

Complete each build before verification. The combined-LTO driver is the release
path. Production Rust panics abort and UB/debug instrumentation is disabled.
Test profiles enable the instrumentation while retaining optimization. Every
C++ compile gets libstdc++ assertions
and libc++ FAST for production or DEBUG for test profiles. Do not enable
ABI-changing libstdc++ debug containers. Keep CFI integer normalization,
CET instrumentation, overflow checks and native sanitizer traps.

All five owned Clippy groups default to deny. Retain --no-deps -D warnings and native
-Weverything/-Werror. New allowances need specific reasons. Format owned Rust
with cargo fmt --package irralloc, the primitive manifest's formatter, and
rustfmt for standalone tests. The root clang-format policy excludes vendor/.

Implementation changes require relevant fixtures and the full matrix unless
the task explicitly waives them. Execute them through the selected local or CI
route. tests/matrix.py covers nineteen profiles and
independent LTO/CFI probes. Include compatibility_check.py for ordinary,
tolerant, warnings-as-errors and zero-on-alloc profiles. Tiny metadata uses
dedicated drivers. Enforced MPK
on unsupported hardware verifies startup rejection and applicable focused
checks; it does not establish the hardware path. Test both supported C++
standard libraries when changing assertion or exception behavior.
The gVisor syscall shim runs for every profile, including the explicitly disabled
compatibility profile and enforced-MPK rejection. It does not run runsc.

For changes to arithmetic, bitmaps, allocator bookkeeping, type metadata,
access checks, or bootstrap and resize admission, run the relevant Kani proofs
in `tests/kani/`.
Use the Loom tests in `tests/loom/` for changes to claim registration, reference
reclamation, process option selection, mutex handoff, and fork lock order or
resize admission. Follow the
[Rust verification commands](docs/VERIFICATION.md#rust-verification-with-kani-and-loom)
to provision verified tooling and run offline. Keep verifier dependencies out
of the allocator's frozen graph. Record proof variants, input assumptions,
schedule bounds and completed results in the restricted archive. Use native
fixtures for the kernel, hardware and foreign-language behavior.

Heavy Kani tests, including the archived resource-limit replays, are opt-in.
Keep them out of CI, default verifier commands, matrices and routine change
validation. Warn the user about expected RAM, temporary disk use and runtime,
including unknown estimates, and obtain explicit approval for the named
harness before running it. A general request for local validation does not
authorize heavy Kani tests. When a heavy harness is implemented, update this
file, the applicable agent entry points and verifier instructions with these
rules before publication.

The interpreter pin is nightly-2026-11-28, shared by `tests/miri_check.py` and
its exporter.

Miri checks the Rust bookkeeping model. Preserve an execution order explicitly
requested by the user; the CI workflows otherwise run independently.
See docs/MIRI.md. Use the pinned nightly and the
tests/miri Cargo profile, both Stacked Borrows and Tree Borrows with implicit
writes, strict provenance, symbolic alignment, recursive validation, full error
backtraces, maximum preemption and multiple seeds. Keep validation, aliasing,
alignment, race, weak-memory and leak checks enabled. Expected-UB canaries must
be rejected; an unavailable checker is not a passing result.

The harness imports actual bookkeeping modules but models OS/state/futex
operations; never present it as executing the native DSO or validating kernel,
MPK, CFI/CET, partial unmaps or C++ paths. Trace logging is tested separately
from multi-seed execution; record actual flags, input hashes, seeds, results,
logging/retention and limitations. Do not disable checks to hide a finding.
Fix genuine allocator findings and validate the affected native profiles through
the selected route. Keep toolchain std-vendor dependencies outside the allocator's
frozen local graph.

## Documentation and private evidence

Describe current behavior, requirements and limits without conversational
history, personal contact details or unsupported security claims. Explain a
mechanism's purpose before its rules, define technical terms on first use and
write complete sentences for readers encountering the project for the first
time. Legal notices describe licensing and attribution; development procedures
belong in contributor guidance. Preserve required copyright and upstream notices.
Keep commands runnable and links valid.
Keep current behavior, runnable verification commands and test fixtures with
the source. Use `internal/restricted-history` for verification outputs,
security reviews, defect and remediation records, benchmark results, dated
import records and superseded designs. Its `docs/ARCHIVE.md` is the archive
index. Access to the contents requires authorization.

Retain source and binary hashes, tool versions, configuration and terminal
results with archived evidence. Run `tests/evidence_check.py` before exporting
native records. Keep generated binaries and build caches outside tracked source.

## Authorized publication

Use a dedicated work branch. A direct push to private `master` requires user
authorization. For an authorized branch merge, push the signed and signed-off
work branch, then sign, push and verify the merge into `master`. Delete the
work branch after verifying remote `master`. Preserve newer remote work and
the archive branch. Follow the CI token restrictions, trigger guards and cache
exclusions. Do not change workflow settings or billing.

Public releases require explicit approval. Export the approved source tree
from private `master`. Keep development history and restricted refs private.
