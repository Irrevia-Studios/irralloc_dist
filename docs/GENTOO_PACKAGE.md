# Build the Gentoo live package

The [Gentoo overlay](../packaging/gentoo) provides `dev-libs/irralloc-9999`.
Register its absolute directory in `/etc/portage/repos.conf/irralloc.conf`:

```ini
[irralloc]
location = /path/to/irralloc/packaging/gentoo
masters = gentoo
auto-sync = no
```

Accept the live version with `=dev-libs/irralloc-9999 **` in
`package.accept_keywords` and run `emerge --ask dev-libs/irralloc`. The
ebuild fetches the complete Git tree. Its Cargo phase resolves the frozen local
sources offline.

## Select tools and tests

The [ebuild](../packaging/gentoo/dev-libs/irralloc/irralloc-9999.ebuild) selects
LLVM slot 23 through `llvm-r2`. It needs Clang with extra tools, LLVM, LLD and
Polly, and Rust with Clippy, Rustfmt and rust-src. GCC requires its `cxx` USE
flag. The build also needs Python, Git and zlib. Package resolution supplies
the tools, and the driver checks the exact compiler versions.
[Build prerequisites](BUILD.md#prerequisites)

The test USE flag adds libsodium and libc++/libc++abi. With Portage testing
enabled, `src_test()` runs the full [package driver](../packaging/check.py)
against the completed build, including its native matrix. Use the
[verification guide](VERIFICATION.md) to interpret results.

## Inspect the payload

The recipe installs the baseline-CPU production shared library, C/C++ header,
pkg-config metadata, startup notes and retained notices. The build retains
combined full LTO, native traps, Rust overflow checks and standard-library
assertions. The installer resolves GCC/glibc license texts from the Gentoo
master repository through Portage. Applications opt in at startup or link
time. The recipe leaves system-wide preload configuration alone.
[Runtime requirements](BUILD.md#startup-integration) ·
[Distribution notices](DISTRIBUTION_LICENSES.md)
