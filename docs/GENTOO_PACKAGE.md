# Gentoo overlay

irralloc packages install the allocator shared library, public header,
pkg-config metadata and required notices. Applications select the library
by linking or startup preload. Full link-time optimization (LTO) combines
the Rust and native inputs in the dynamically linked shared object (DSO).

`packaging/gentoo` is a local overlay containing the live
`dev-libs/irralloc-9999` ebuild. Register its absolute path in
`/etc/portage/repos.conf/irralloc.conf`:

```ini
[irralloc]
location = /path/to/irralloc/packaging/gentoo
masters = gentoo
auto-sync = no
```

Accept the live version with `=dev-libs/irralloc-9999 **` in
`package.accept_keywords`, then run `emerge --ask dev-libs/irralloc`. The live
ebuild fetches the complete Git source, including vendored dependencies. Cargo
builds offline. The source
and compiler policy in [BUILD.md](BUILD.md) determines compatible versions;
package dependency resolution alone does not establish compiler compatibility.
Portage supplies Clang with its extra tools, LLVM, LLD and Polly in the slot
selected by llvm-r2, plus Rust with Clippy, Rustfmt and rust-src. GCC requires
its cxx USE flag. Python, Git and zlib are explicit build dependencies.
Select matching package-installed compiler versions before building. A clean environment must select those tools without inherited host
paths. The driver supplies combined full LTO and mandatory hardening rather
than consuming distribution CFLAGS/LDFLAGS.

The package builds for the baseline CPU with Rust UB/debug instrumentation
disabled, libstdc++ assertions and Polly. Overflow checks and native sanitizer
traps remain enabled. It installs the shared object, public header,
pkg-config metadata, startup notes and dependency/runtime license notices.
Gentoo's repository supplies the referenced GCC/glibc license texts; the
installer resolves that repository through Portage. It does not install a
system-wide preload configuration. See [DISTRIBUTION_LICENSES.md](DISTRIBUTION_LICENSES.md).

## Test phase

The `src_test()` hook runs `packaging/check.py` when the test USE flag and
Portage test phase are enabled. That driver exercises the completed package
build and the documented native configuration matrix.
