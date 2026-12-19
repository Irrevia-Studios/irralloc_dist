# GitHub Actions scope

Six independent workflows run on trusted `master` pushes. Use the workflow
name, repository and tested commit when reading a result. The guards reject
branch deletions and repository mismatches. Public snapshot workflows also
reject Dependabot actors. Ordinary work branches do not trigger these runs.

| Workflow | Observable result |
| --- | --- |
| [Distribution CI](../.github/workflows/distros.yml) | Arch Linux, Fedora 45, Debian trixie and Ubuntu 26.04 containers. Development checks, integer oracles, production and optimized UB, staged notices, native package build, installation and consumer smoke. |
| [Native test suite](../.github/workflows/native.yml) | Full package driver with nineteen native profiles, libc++ profiles, global C++ replacements disabled in a separate run, LTO/CFI controls and Polly probes. |
| [Clippy and formatting](../.github/workflows/lint.yml) | All five owned Clippy groups for three canary selections and the Rust adapter. Rustfmt and clang-format for owned code and standalone fixtures. |
| [Miri bookkeeping checks](../.github/workflows/miri.yml) | Separate Stacked Borrows and Tree Borrows jobs, 64 seeds each, two positive traces and six expected-UB rejections across the workflow. |
| [Allocator code verification](../.github/workflows/verification.yml) | Independent AddressSanitizer and LeakSanitizer, ThreadSanitizer, routine Kani and locked Loom jobs. |
| [CodeQL](../.github/workflows/codeql.yml) | Security, maintainability and reliability queries for Rust, C/C++, Python and GitHub Actions, when code scanning is available. |

The native jobs use the compiled allocator. Miri imports bookkeeping with
modeled OS/state/futex behavior. The sanitizer jobs use dedicated
fixtures. Actual coverage depends on the compiler, runtime and
hardware exercised. [Verification guide](VERIFICATION.md)

## Jobs and toolchain inputs

Jobs use the `ubuntu-26.04` GitHub-hosted runner. Actions are pinned by commit
and official container images by digest. The only host bind
mount is the checkout. The container bootstrap applies a fixed environment
allowlist, `no-new-privileges`, and no persisted checkout credentials, host
credential directories or Docker socket. The native suite limits the container
to 1.5 CPUs, 6 GiB of memory and no additional swap to leave resources for
the hosted VM and daemon. Workflows cancel superseded runs and retain
separate deadlines. [Container driver](../.github/ci/container.py)

Allocator build and test jobs start with fresh build, Cargo and toolchain
directories. No cache restore/save action is used, and incremental build and
compiler caches are disabled. The bootstrap requires a SHA-256 pin for
downloaded `.asc` and `.sig` files. It checks each Rust manifest signature
against its pin before passing it to GnuPG, verifies the manifest with the
pinned Rust release key, then checks component hashes before extraction.
LLVM uses its pinned archive hash.
The bootstrap extracts required tools, links, headers, Clang resources and
platform runtimes. The LLVM zstd decoder explicitly allows the archive's 1 GiB
window. The selector validates installed tool and source hashes. Regressions
exercise bootstrap and timeout handling. A job-local Git config trusts only
the checked-out path across container ownership changes.
[Toolchain bootstrap](../.github/ci/toolchain.py)

The hosted VM sets `kernel.core_pattern=core` before container startup.
Containers set the core limit to zero before package installation and test
execution. The regular file pattern lets the limit prevent startup of a
piped host collector during deliberate fatal-signal tests. The native driver
also applies a mapping filter. Those are distinct controls.
[Linux core files](https://man7.org/linux/man-pages/man5/core.5.html)

The lint driver selects explicit library targets and checks custom fixture
formatting. Miri retains bounded diagnostic excerpts with full-stream hashes.
The thread sanitizer rebuilds std offline from signed rust-src. Kani uses a
checksum-pinned release and matching signed nightly. Loom fetches its locked
graph in a dedicated Cargo home and runs the schedules offline.
[Lint driver](../tests/lint_check.py) · [Interpreter limits](MIRI.md)

## Code scanning

CodeQL uses the `security-and-quality` query suite and excludes `vendor/` in its
source scan configuration. The C/C++ extractor infers compiler flags and
include paths. The Rust extractor can run Cargo build scripts on the runner's
toolchain. The allocator build and runtime checks use their own pinned drivers.
[Scan configuration](../.github/codeql/codeql-config.yml) · [CodeQL build options](https://docs.github.com/en/code-security/reference/code-scanning/codeql/build-options-for-compiled-languages)

The workflow supplies advanced setup. GitHub Code Security is required in the
private repository. The availability job checks the code scanning API with read
access. When GitHub reports that Code Security is disabled, the workflow
records a notice and skips analysis. Each language job uploads its own results
with `security-events: write`.
[GitHub code scanning setup](https://docs.github.com/en/code-security/how-tos/find-and-fix-code-vulnerabilities/configure-code-scanning/configuring-advanced-setup-for-code-scanning)

## Package publication

Build and check jobs have read-only contents access. The separate release
publisher has contents-write access and receives its short-lived token after
the package-job boundary. The distro containers receive no publishing token.

Distribution CI builds from an archive of the exact commit with verified
upstream compilers. It runs development checks, integer oracles, production
and optimized UB in each distro. Recipe-level full check hooks are omitted in
those packaging runs because the Native workflow runs the full driver. Each
package is installed with its native package manager and smoke-tested.
[Package scope](DISTRO_PACKAGES.md) · [CI package driver](../.github/ci/packages.py)

Private development checks compare vendor objects and applied patch paths and
record historical signatures. The public exporter checks them in the private
checkout and records the exported vendor tree in the public repository's
SHA-256 format. Public workflows that use the vendor source check verify
the installed tree against that value. Source-only archives retain their
other development checks.

Publication requires four passing distro jobs for the same source. The
publisher checks the package names, checksums, provenance and that `master`
still points to the tested commit. It compares the digest of each completed
draft upload with the pre-upload digest of the verified file, then checks
`master` again before publication. Private tags contain source SHA, run ID
and attempt.
Public tags are `v` plus the manifest version. Packages are unsigned.
An interrupted upload may leave a draft. Native and Miri execute independently
of this package publication gate.
[Publisher](../.github/ci/publish.py)

## Verify a Dependabot proposal

Private Dependabot checks GitHub Actions weekly on `master`, excluding
`vendor/**` and `verification/**`. Public snapshots omit its configuration
and require Dependabot disabled in the distribution repository settings.

Run `python3 .github/ci/verify_dependabot.py NUMBER` from a trusted private
checkout before merging a proposal. It verifies the reserved bot account ID,
matching repository and base, full commit list and PR head, verified commit
signatures, and web-flow committer. It checks the downloaded web-flow key file
against its pinned SHA-256 before passing it to GnuPG. It independently checks
the detached signature and payload for each commit with the pinned primary
fingerprint `968479A1AFF927E37D1A566BB5690EEEBB952194`. A key rotation requires
review of the new key and its file digest. A final head check identifies the
reviewed SHA.
[Verification guard](../.github/ci/verify_dependabot.py) ·
[GitHub web-flow key](https://github.com/web-flow.gpg)

Review the diff and recheck head and base before an authorized merge.
Publish only the exact reviewed change. Verify the updated remote `master`
before deleting the work branch, and retain the branch if its head moved.
The verification command uses local `gh`, HTTPS `curl` and GPG and performs
no merge or PR-code execution.
