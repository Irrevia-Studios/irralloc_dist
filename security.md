# Vulnerability reports

Report implementation defects or violations of documented irralloc guarantees
to an authorized maintainer through an established private channel. Remove
credentials and unrelated personal data from reports.
Store retained findings, remediation records and verification evidence on
`internal/restricted-history` with access limited to authorized reviewers.

## Scope

The supported scope is x86-64 Linux ELF LP64 and the published
[allocation contracts](docs/CONTRACT.md), [reference lifetimes](docs/REFERENCE_COUNTS.md)
and [protection boundaries](docs/HARDENING.md).

Reports should identify observed behavior against a documented allocation or
protection contract. Callers are responsible for foreign pointer validity,
payload synchronization and C++ object lifetime. The native Rust GlobalAlloc
adapter follows the same DSO ownership and startup-loading contracts.

## Reproduction evidence

Include the repository revision, compiler and C++ library versions, relevant
CPU/kernel details, exact build/run commands, configuration and loading method.
Supply a minimal reproducer, expected/observed behavior, impact and the affected
contract. Logs, IR, assembly, ELF evidence or a fault/trap location can support
validation.

Reference-count and concurrency reports need the allocation lifecycle and
synchronization used.

Follow-up stays in the private reporting thread for triage, missing evidence, validation and
disclosure coordination.
