# Review irralloc

Use the [canonical instructions](../AGENTS.md) and the
[pinned build procedure](../docs/BUILD.md). A finding should identify a
reachable source path, the contract it affects and observable evidence.
Establish whether the user chose local tests or CI before executing them.
Keep defect and verification records on `internal/restricted-history`
for authorized reviewers.

Review ownership from allocation through resize, failure, retirement and
reclamation. Check checked geometry, slab/sample type segregation,
quarantine, zeroing, canary selection, retained references and fork lock
order. Generic free must recover the original allocation's policy. Check
the type and entry version independently of aliases and check sampling.
Review native and FFI changes for ABI widths, lifetime, callback behavior,
reentry, cancellation and exception boundaries.

Require a local reason and caller safety contract for unavoidable unsafe
operations. Production Rust panics abort. Preserve maintained upstream
patches, provenance and retained notices. Report compiler, hardware,
native-fixture and modeled execution observations with their actual scope.
[Protection limits](../docs/HARDENING.md) · [Unsafe boundaries](../docs/UNSAFE.md)

Use [Kani and Loom](../docs/VERIFICATION.md#rust-verification-with-kani-and-loom)
for applicable bounded checks. Review the actual inputs, assumptions, bounds
and terminal results. Heavy Kani harnesses require separate approval for the
named harness and stated resource estimates. Keep them out of routine checks
and CI. Update the applicable agent and verification guidance when a heavy
harness is implemented.
