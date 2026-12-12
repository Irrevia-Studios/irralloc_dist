# Reporting an irralloc vulnerability

Use an established private channel with an authorized maintainer. Identify the
documented contract and the behavior you observed. Remove credentials and
unrelated personal data before sharing evidence.

## Scope

The supported target is x86-64 Linux ELF LP64. Reports can cover the native
allocator, its typed interfaces and the Rust global-allocator adapter.
Callers supply valid foreign pointers, synchronize payload access and manage C++
object lifetimes. [Allocation contract](docs/CONTRACT.md) ·
[Reference lifetimes](docs/REFERENCE_COUNTS.md) · [Protection limits](docs/HARDENING.md)

## Evidence for triage

- Identify the source revision, allocator configuration, loading method, CPU,
  kernel, compiler and C++ standard library.
- Give the expected result, observed result and impact, with the smallest
  evidence needed to reproduce the discrepancy privately. Include the exact
  build and test commands and any relevant diagnostic.
- For a lifetime or concurrency report, identify the allocation's ownership
  transitions and the synchronization used. Attach relevant logs, IR, assembly
  or binary observations when they help locate the defect.

Keep triage and follow-up in the private reporting thread. Maintainers retain
findings, remediation records and verification evidence on
`internal/restricted-history` for authorized reviewers.
