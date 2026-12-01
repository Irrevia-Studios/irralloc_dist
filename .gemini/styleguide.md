# Reviewing irralloc

Use AGENTS.md for the canonical project requirements and docs/BUILD.md for the
supported offline full-LTO build. Review x86-64 Linux allocator behavior before
style. Tie findings to a reachable source path and concrete invariant.
Ask whether tests should run locally or through CI unless the user has already
chosen for the task. Archive verification evidence and defect records on
`internal/restricted-history`; access requires authorization.

Check allocation ownership, checked geometry, permanent type segregation,
reference-held lifetime, quarantine, zeroing, canaries and fork synchronization.
Generic free must recover the allocation's stored type and lifetime policy.
Trace allocation, in-place and moving resize, failure rollback, retirement and
final reclamation together. Check bounds, ABI widths, lifetime, lock ordering,
reentrancy, cancellation and exception boundaries in native/FFI changes.
Production Rust panics abort. Use the [Kani and Loom commands](../docs/VERIFICATION.md#rust-verification-with-kani-and-loom)
for applicable changes to arithmetic, packed state, or concurrency. Check the
reported inputs and bounds before drawing conclusions from either verifier.
Heavy Kani tests stay out of CI and routine validation. Warn about expected
RAM, temporary disk use and runtime, then obtain explicit approval for the
named harness before running it. Update the agent guidance and verifier
instructions after implementing a heavy harness.

Require local reasons and caller safety contracts for necessary unsafe code.
Keep upstream licenses, complete dependency history and recorded local patches.
Check hardware prerequisites separately from compiler instrumentation. Use
the tested source revision and terminal results when reviewing verification.
