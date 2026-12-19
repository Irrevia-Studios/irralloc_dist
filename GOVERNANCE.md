# irralloc Governance

## Scope and authority

Maintainers review changes against the allocator contracts and the project's
validation rules. Follow the repository instructions for implementation,
validation, signing, and integration. Obtain explicit authorization for ABI
additions and for changes that require separate approval under the repository
rules. [Repository instructions](AGENTS.md)

## Decisions and exceptions

When changing an established rule or approving an exception, record the
affected provision, approved scope, who authorized it, the effective revision,
and the supporting evidence. An approved revision supersedes earlier policy
only for the provisions it names. Update the governing document when the
behavior changes. [Allocator contract](docs/CONTRACT.md) ·
[Unsafe boundaries](docs/UNSAFE.md) · [Dependencies](docs/DEPENDENCIES.md)

## Validation and evidence

AI agents must read and follow the validation requirements in
[AGENTS.md](AGENTS.md#validate-the-affected-claim).

Record the source revision, build configuration, toolchain, artifact digest,
and terminal result. Identify each check as completed, waived, incomplete, or
blocked. Identify the library and configuration tested in live verification
records. Use the build and verification guides to interpret completion
markers, matrix checks, and archived reports. Retain restricted verification
and defect records on `internal/restricted-history`. [Build guide](docs/BUILD.md) ·
[Verification guide](docs/VERIFICATION.md#read-a-completed-report) · [CI guide](docs/CI.md)

## Integration and publication

Use a work branch and preserve concurrent contributions. Sign and sign off
project-authored commits. Use the private development commit trailer specified
in the repository instructions. Push only within the authorization given for
the work. [Commit requirements](AGENTS.md#document-and-publish)

Direct pushes to private `master` require explicit authorization. For an
authorized merge, sign and sign off the merge commit, push it, and verify that
remote `master` contains the approved work tip before deleting the work branch.
Preserve the branch if its remote tip has moved beyond the approved work.

A public release requires separate approval for the exact private `master`
commit to export. Use the distribution repository's release procedure to
publish the approved source snapshot. Keep private development history,
restricted refs, and internal evidence outside the public export.
[Package publication checks](docs/CI.md#package-publication)

## Conduct

In project spaces, follow the [Code of Conduct](CODE_OF_CONDUCT.md).
