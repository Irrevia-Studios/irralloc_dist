# Build Fedora, Debian and Ubuntu packages

The [Fedora spec](../packaging/fedora/irralloc.spec) and [Debian-family recipe](../debian)
install the production shared library, header, pkg-config file and
notices. Both target the baseline CPU with combined Rust/C/C++ LTO.
Applications select the allocator at link time or process startup.
The recipes make no system-wide preload change.

## Fedora RPM

Install the spec's build requirements and select the matching compiler
components on PATH. From the complete checkout, archive the source under the
prefix declared by the spec. For version 1.0.1:

```sh
rpmroot="$PWD/builds/rpmbuild"
mkdir -p "$rpmroot/SOURCES"
git archive --format=tar.gz --prefix=irralloc-1.0.1/ HEAD \
    > "$rpmroot/SOURCES/irralloc-1.0.1.tar.gz"
rpmbuild -ba --define "_topdir $rpmroot" packaging/fedora/irralloc.spec
```

Pass `--without tests` to skip the full check hook and its libsodium and
libc++ requirements. The spec disables automatic RPM compiler-flag injection
and unsets RPM's `CONFIG_SITE` before invoking the driver. Use a clean build
environment with the intended tools.
[Package dependencies](PACKAGE_DEPENDENCIES.md)

## Debian and Ubuntu binary packages

Install the `debian/control` requirements and the normal build-essential
set. Supply the [verified upstream compilers](PACKAGE_DEPENDENCIES.md#debian-compiler-inputs)
through `IRRALLOC_LLVM_ROOT` and `IRRALLOC_RUST_ROOT`. The recipe checks the
installed compiler files and fails on missing prefixes. Toolchain provisioning
is a separate step.

```sh
dpkg-buildpackage --build=binary --no-sign
```

To build without the full package test hook:

```sh
DEB_BUILD_OPTIONS=nocheck DEB_BUILD_PROFILES=nocheck \
    dpkg-buildpackage --build=binary --no-sign
```

The package uses the multiarch library directory and derives system-runtime
dependencies from the ELF. The preload library has no versioned shlibs ABI.
Notice paths and bytes are preserved under `/usr/share/doc/irralloc`.
The Debian changelog is compressed normally. [Recipe](../debian/rules) ·
[Installed notices](DISTRIBUTION_LICENSES.md)

## Verify what installed

After installing or staging the package, run the consumer, ELF and notice
checker. On Fedora:

```sh
python3 packaging/smoke.py --library /usr/lib64/libirralloc.so \
    --licensedir /usr/share/licenses/irralloc --output builds/package-smoke
```

For a Debian-family system, use the selected toolchain and multiarch paths:

```sh
python3 packaging/official_toolchain.py -- python3 packaging/smoke.py \
    --library /usr/lib/x86_64-linux-gnu/libirralloc.so \
    --licensedir /usr/share/doc/irralloc --output builds/package-smoke
```

The checker records command durations and inspects the package payload as
installed. The full native matrix runs through `packaging/check.py`.

## Identify CI assets

Distribution CI produces Arch `.pkg.tar.zst`, Fedora `.rpm` and distinct Debian
and Ubuntu `.deb` assets from the same commit. It installs each package and
runs the checker. Fedora 45's job allows an unsigned RPM only for the job's
own locally built package after checking its copied SHA-256. Debian-family
jobs explicitly retain the notice directory in minimal containers. Native
and Miri workflows run independently. Packages, checksums and provenance are
published together after the four distro jobs pass. Verify the applicable
manifest with `sha256sum -c SHA256SUMS-DISTRO` before installation.
[CI release scope](CI.md#package-publication)
