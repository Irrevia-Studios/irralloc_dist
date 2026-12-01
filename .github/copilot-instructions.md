# Working on irralloc

Read [AGENTS.md](../AGENTS.md) for canonical development instructions.
irralloc targets x86-64 Linux ELF LP64 with 4096-byte pages.
Before tests, ask whether the user wants local execution or CI unless the choice
is already explicit for the task. Archive verification evidence and defect
records on `internal/restricted-history`; access requires authorization.

Preserve ownership, full type checks, reference-held storage, protection and
fork synchronization. Keep ABI declarations, Rust FFI and native exports aligned.
Only complete access claims select the direct active-canary lottery. Preserve
privileged diagnostic opt-out, adjacent/inactive checks, zeroing and quarantine.
Lifetime claims prohibit refcount operations; coverage enforces known typed
operations and queries. Neither contract is lottery-selected or reversible.
Do not introduce unsafe code for performance. Use it only for operations that
are unavoidable in safe Rust, documenting why and the applicable safety proof.
Document caller obligations in `# Safety` sections for new/changed unsafe entry
points as well as justifying their local unsafe blocks.
Use the pinned offline combined-LTO build and retain all five owned Clippy
groups and native warning checks.

Production Rust panics abort and UB/debug checks stay off. C++ compiles always
receive libstdc++ assertions and libc++ FAST in
production or DEBUG in test builds. Do not enable libstdc++ debug containers.

Never ship hand-rolled cryptography; use upstream implementations unless
an exception is explicitly requested and documented. Record the current pins
and local changes in the source ledgers.
The maintained limited adaptation in vendor/irralloc-siphash is no_std,
forbids unsafe code and has separate upstream-comparison guidance in its
AGENTS.md and UPSTREAM.md. Read them before changing that snapshot. Its formatting
and source selection are explicit exceptions to the full-subtree rules.
Retain complete vendor subtrees and licenses. Preserve the directly applied
software-only chacha20 patch and its provenance. Exclude vendor/ from formatting.
See [BUILD.md](../docs/BUILD.md) for commands and matrix profiles. Report actual
results and unavailable hardware paths. Sign and sign off authored commits.
Use the [Kani and Loom commands](../docs/VERIFICATION.md#rust-verification-with-kani-and-loom)
for applicable changes. Report the checked inputs, assumptions, and bounds.
Heavy Kani tests stay out of CI and routine validation. Warn about expected
RAM, temporary disk use and runtime, then obtain explicit approval for the
named harness before running it. Update the agent guidance and verifier
instructions after implementing a heavy harness.
Private development commits use the `Assisted-by` trailer in AGENTS.md.
Obtain the represented identity, model, effort and any extra parameters from
the user before committing.
The public release subject is `v` followed by the library version in the root
`Cargo.toml`. `Signed-off-by` is its only trailer.
