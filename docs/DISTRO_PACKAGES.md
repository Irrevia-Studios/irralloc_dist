# Fedora and Debian-family packages

irralloc packages install the allocator shared library, public header,
pkg-config metadata and required notices. Applications select the library
by linking or startup preload. Full link-time optimization (LTO) combines
the Rust and native inputs in the dynamically linked shared object (DSO).

The source tree contains the Fedora recipe at
[`packaging/fedora/irralloc.spec`](../packaging/fedora/irralloc.spec) and the
Debian/Ubuntu recipe under [`debian/`](../debian). Both install the production
DSO, public header, pkg-config metadata and retained license notices. Applications
select the allocator at link or startup; the packages do not change system-wide
preload configuration.

## Fedora

Install the spec's build requirements through the distribution's signed package
repositories. These include Fedora Clang, LLVM, LLD, Polly, Rust, Cargo, Clippy,
Rustfmt and rust-src. Select them on PATH in a clean build environment, then
create a complete source archive from the checkout:

```sh
rpmroot="$PWD/builds/rpmbuild"
mkdir -p "$rpmroot/SOURCES"
git archive --format=tar.gz --prefix=irralloc-1.0.0/ HEAD \
    > "$rpmroot/SOURCES/irralloc-1.0.0.tar.gz"
rpmbuild -ba --define "_topdir $rpmroot" packaging/fedora/irralloc.spec
```

`--without tests` skips the full native check phase and its libsodium requirement.
The shared installer stages library files under the distribution's library
directory and notices under `/usr/share/licenses/irralloc`. Normal RPM stripping
remains enabled; the driver supplies its own combined full LTO and hardening.
The spec disables RPM's automatic compiler-flag injection and removes RPM's
Autoconf-only `CONFIG_SITE` variable before invoking the driver. This does not
replace the builder's responsibility to provide a clean environment.

## Debian and Ubuntu

Install the `debian/control` build requirements in addition to normal
`build-essential`. Provide the verified upstream LLVM/Rust installations listed in
[PACKAGE_DEPENDENCIES.md](PACKAGE_DEPENDENCIES.md#debian-compiler-inputs), and set
IRRALLOC_LLVM_ROOT and IRRALLOC_RUST_ROOT to their prefixes. The recipe checks
those inputs before building. Installing `debian/control` dependencies in an
otherwise clean chroot does not provide the pinned upstream compilers. The
builder must provision them first; the recipe fails with the missing-prefix
diagnostic instead of downloading tools or substituting another compiler.
From the complete source tree:

```sh
dpkg-buildpackage --build=binary --no-sign
```

For package construction with separate lightweight smoke checks:

```sh
DEB_BUILD_OPTIONS=nocheck DEB_BUILD_PROFILES=nocheck \
    dpkg-buildpackage --build=binary --no-sign
```

This skips the full native suites and their libsodium build dependency. Package
construction and payload smoke tests remain separate from a native-matrix run.
The recipe uses the multiarch library directory, generates system-runtime
dependencies from the installed ELF and retains notices under
`/usr/share/doc/irralloc`. The unversioned preload DSO has no invented shlibs ABI.
The notice inventory and its listed files retain their original paths and bytes
through package construction; the Debian changelog is compressed normally.

Both recipes keep production Rust UB/debug instrumentation disabled while
retaining overflow checks, native traps, C++ assertions and combined full LTO.
See [DISTRIBUTION_LICENSES.md](DISTRIBUTION_LICENSES.md) for the source/runtime
license inventory and [VERIFICATION.md](VERIFICATION.md) for test coverage
and result interpretation.

## Lightweight package checks

Run the small consumer and ELF checker after staging or installing the package.
On Fedora:

```sh
python3 packaging/smoke.py --library /usr/lib64/libirralloc.so \
    --licensedir /usr/share/licenses/irralloc --output builds/package-smoke
```

For a Debian package, use its selected compilers and multiarch paths:

```sh
python3 packaging/official_toolchain.py -- python3 packaging/smoke.py \
    --library /usr/lib/x86_64-linux-gnu/libirralloc.so \
    --licensedir /usr/share/doc/irralloc --output builds/package-smoke
```

The checker records total and per-command time. Its sixteen commands cover
three small consumer compiles, four program runs, pkgconf and ELF inspection.
Notice hashes are checked locally. Package builds, toolchain preparation,
dependency audits and full native suites are separate operations.

## CI release assets

On `master` pushes, Distribution CI runs these recipes and the root
`PKGBUILD`. It installs each package and runs the consumer smoke checker.
Arch produces `.pkg.tar.zst`, Fedora `.rpm`, and Debian and Ubuntu separate
`.deb` assets. Packaging uses the verified upstream toolchain and runs distro
checks and installed-package smoke tests. The full native suites run in their
own workflow.

Publication requires four passing package jobs for the same commit. Native
and Miri run independently. Private CI publishes a prerelease with a unique CI
tag. Public CI releases use the library version. Both include unsigned
packages, SHA-256 manifests and provenance JSON. Place the checksum file beside
its package and run `sha256sum -c SHA256SUMS-DISTRO` before installation.
[CI release gates](CI.md)
