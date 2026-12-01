# Continuous integration

GitHub Actions runs four workflows on `master` pushes in each repository.
Results identify the tested revision and scope. Native suites exercise the
compiled library. Miri interprets Rust bookkeeping with modeled OS boundaries.

Each job requires a push to its repository and branch. The guards exclude
branch deletions and, in the distribution repository, Dependabot pushes.

| Workflow | Executed scope |
| --- | --- |
| Distribution CI | Arch Linux, Fedora, Debian and Ubuntu official containers; development checks, integer oracles, production and optimized undefined-behavior (UB) profiles, license staging, native recipe builds and installed-package smoke checks |
| Native test suite | Full package check driver, including the nineteen-profile matrix, libc++ profiles, C++ replacement-disabled checks, link-time optimization (LTO), control-flow integrity (CFI) controls and Polly probes |
| Miri bookkeeping checks | Pinned nightly, both borrow models with 64 seeds, two positive traces and six expected-UB rejections; modeled OS/state/futex boundaries |
| Clippy and formatting | Matching pinned Clippy with all five groups denied for the allocator's three canary selections and the Rust adapter; Rustfmt and clang-format checks for owned sources and standalone fixtures |

Actions and container images are pinned by commit or digest. Jobs use hosted
runners and checkout credentials that are not persisted. Build jobs have only
read-only contents permission. The separate release publisher has contents-write
permission; its built-in token is scoped to that step and never
passed into a distro container. No container is built or published. Job deadlines
and per-workflow concurrency bound execution.

Every job starts from fresh toolchain, Cargo and build directories. No cache
restore or save action is used. Incremental compilation, compiler caches and
package-manager download retention are disabled. Compiler archives are checked
before extraction: Rust component hashes come from a signature-verified release
manifest, and LLVM uses the pinned SHA-256 in the official toolchain profile.
The Rust public release key used for verification is retained at
`.github/ci/rust-release-key.asc` with the active bootstrap sources.
Native tools are checked again by the executable/source hash selector.
The LLVM zstd decoder permits the release archive's 1 GiB window explicitly.
Only the pinned native tools, their link targets, headers, Clang resources and
platform runtimes are extracted. Unused tools and static SDK libraries are
excluded to fit hosted-runner disks; component archives are removed after use.
Subprocess failures retain their stdout/stderr diagnostics. A job-local Git
config trusts only the exact checkout path across container ownership changes.
Bootstrap regression fixtures check the decoder, ownership boundary and errors
before compiler installation.

Before starting containers, the disposable hosted VM sets
`kernel.core_pattern=core` and verifies that it is a regular file pattern.
Every container sets a zero core limit before package installation or tests.
Linux honors that limit for regular core files, so deliberate fatal-signal
fixtures cannot start the host's pipe collector. This is an ephemeral VM
setting, separate from repository Actions settings. The policy preserves the
native fixtures' normal loader behavior, sanitizer checks, expected signals
and timeouts.

The checked-out workspace is the only host bind mount. Containers receive a
fixed environment allowlist, without checkout credentials, host credential
directories or the Docker socket. They run with `no-new-privileges`, without
privileged mode. The shared runner validates official image names and digests,
installs prerequisites, verifies fresh toolchains and propagates suite failures.
Structured JSON reports expose bounded nested-fixture output for diagnosis.
Release and optimized-UB configurations remain separate.

The lint workflow runs independently of the native matrix. It uses the shared
fresh-container bootstrap and has a 20-minute deadline. Its driver is
`python3 tests/lint_check.py --output builds/ci-lint`. Clippy selects the library
targets explicitly: standalone files under `tests/` use custom drivers, not
Cargo's integration-test harness. Formatting checks include those fixtures and
the primitive and wrapper manifests; vendored implementations are not formatted.
Each Clippy configuration has a separate fresh target directory. Existing
source-local lint exceptions retain their reasons; diagnostics are not disabled
to make the job pass. This job does not run the native matrix or Miri.

Native drivers also retain their zero file limit and Linux mapping filter.
The filter alone excludes pages but cannot stop a pipe collector from starting.
Linux documents this difference and collector-related process reaping in
[core(5)](https://man7.org/linux/man-pages/man5/core.5.html).

The two Miri borrow models run in independent matrix jobs, each with fresh
tooling and 64 seeds. Both jobs must succeed for the workflow to pass.

Miri retains bounded diagnostic excerpts and full-stream hashes; full trace
streams are not retained or uploaded. Results apply to the bookkeeping harness,
not the native DSO or actual kernel and hardware protection paths.

Workflow configuration does not establish hosted-run success. Distro execution
requires the corresponding container and package repositories to be available.
Hardware-dependent tests retain their existing fallback or startup-rejection
scope. The compiler and source requirements remain in [BUILD.md](BUILD.md).

## Native package releases

Distribution CI invokes the existing root `PKGBUILD` with `makepkg`,
`packaging/fedora/irralloc.spec` with `rpmbuild`, and `debian/rules` through
`dpkg-buildpackage` for Debian and Ubuntu. Each build uses a fresh archive of the
exact checked-out commit and the verified upstream compilers. Recipe-level full
native checks are skipped here because the Native test suite workflow runs them.
Distro production/UB checks still run, and each resulting package is installed by its native package manager and smoke-tested in its
container. Compiler prerequisites are supplied by the verified toolchain rather
than makepkg/RPM dependency resolution.

Private CI compares vendor trees and patch paths against the recorded Git
objects and records signature results. The exporter repeats those checks in
the private checkout and writes the verified vendor tree hash in the
distribution repository's SHA-256 object format. Public native
and distro jobs verify that hash and the checked-out files before running the
source checks in source-archive mode.

Release artifacts contain packages, SHA-256 manifests and provenance records.
Full native and Miri logs stay in CI. Publication requires all four distro
jobs to pass. The publisher checks asset provenance and requires `master` to
still point to the tested commit. It has a 15-minute limit and makes no
polling calls. Native and Miri run independently.

The publisher uploads all twelve assets to a draft and verifies them before
publishing. Packages are unsigned. Private prerelease tags include the source
SHA, run ID and attempt. Public titles and tags are `v` plus the library version
in `Cargo.toml`. The publisher preserves existing releases and the
latest-release selection. An interrupted upload can leave a draft.

## Dependency update proposals

Private Dependabot checks GitHub Actions references weekly. It targets
`master` and excludes `vendor/**` and `verification/**`. CI validates updates
when they reach `master`. The public snapshot excludes Dependabot
configuration. Public release requires Dependabot disabled in the distribution
repository settings.

## Dependabot merge verification

Run `python3 .github/ci/verify_dependabot.py NUMBER` from a trusted private
checkout before merging a Dependabot proposal. The guard requires the
following.

- The reserved Dependabot bot account and numeric account ID as PR author
  and as the mapped author of every commit.
- Head and base in the original repository, with matching repository IDs,
  no fork, and `master` as the target.
- A complete commit list matching the PR head; every commit must have GitHub's
  valid-signature status and the web-flow committer.
- Local verification of each detached signature and payload using the
  [GitHub web-flow public key](https://github.com/web-flow.gpg), with primary
  fingerprint `968479A1AFF927E37D1A566BB5690EEEBB952194` pinned in the guard.

The guard checks the head again after verification and outputs the reviewed
SHA. Merge that exact SHA after reviewing the diff. Recheck the PR head and
repository branch immediately before merging. Record and verify the updated
`master` push before deleting the source branch; retain the branch if its head
changed. A GitHub key rotation requires explicit review of the new fingerprint.

This guard uses authenticated `gh`, HTTPS `curl` and GPG locally. It does not
execute PR code, merge automatically, or add a PR-triggered workflow. GitHub's
signature verification behavior and public signing key are documented in
[commit signature verification](https://docs.github.com/en/authentication/managing-commit-signature-verification/about-commit-signature-verification).
