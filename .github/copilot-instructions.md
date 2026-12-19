# Work on irralloc

Use [AGENTS.md](../AGENTS.md) as the canonical project guidance. The target
is x86-64 Linux ELF LP64 with 4096-byte pages. Establish the user's local
or CI test choice before running allocator suites. Prose-only changes
need link, command and factual checks. Retain verification and defect
evidence on `internal/restricted-history`.

Follow the [documentation rules](../AGENTS.md#document-and-publish) for all
irralloc-owned documentation. The sales-agent guidance is confidential and
proprietary. Keep its contents out of this project and its Git history.

Trace allocation, resize, failure, retirement, reclamation and fork under
the applicable ownership and locking rules. Keep the ABI declarations,
Rust FFI and exports aligned. Preserve permanent slab/sample type placement,
quarantine, zeroing, references and protection independently of the access
diagnostic lotteries. Complete claims select direct active-canary sampling.
Lifetime plus coverage selects reuse zero-scan sampling. Lifetime requires
uncounted ownership and coverage requires known typed operations and queries.
Privileged opt-out restores eligible diagnostics without changing those
semantic contracts. [Contracts](../docs/CONTRACT.md) · [Access claims](../docs/TRUSTED_ACCESS.md)

Use unsafe only for unavoidable operations, with a local justification and
a `# Safety` contract at new or changed entry points. Use maintained upstream
cryptography. Pin the SHA-256 of downloaded signature and key files, including
`.asc` and `.sig`, and check the pin before passing them to GnuPG. Retain source
trees, applicable notices, recorded patches and software-only ChaCha20/Poly1305
selection. The limited `irralloc-siphash` snapshot follows its own safe, no_std
selected-source policy. Read its instructions and upstream record before
editing. Exclude vendor from broad formatting. [Dependency policy](../docs/DEPENDENCIES.md)

Use the pinned offline combined-LTO driver, all five owned Clippy groups and
native warning policy. Apply the shared rustc lint policy to owned allocator
and test code. Compile affected fixtures through their usual drivers,
including standalone fixtures. Production panics abort and Rust UB/debug
checks stay off. Supply libstdc++ assertions and libc++ FAST in production,
and DEBUG with the optimized UB profile. Keep ABI-changing debug containers off.
[Build](../docs/BUILD.md)

Use the applicable [Kani and Loom commands](../docs/VERIFICATION.md#rust-verification-with-kani-and-loom).
Record completed inputs, bounds and results. Heavy Kani harnesses require
named approval with estimated resource use even when local checks were
approved. Exclude them from CI and routine validation. Report unavailable
hardware separately from simulated and compiler-only results.

Sign and sign off project commits. Get explicit private `Assisted-by`
values under the canonical instructions before committing. A public
release commit uses `v` plus the library version and only the maintainer's
`Signed-off-by`. Publish within the user's authorization.
