# Package build dependencies

irralloc package recipes turn the completed allocator library into a native
distribution package. They declare the tools and libraries used by their build,
installation and check phases. Select a clean build environment with the
intended compiler packages on PATH as described in [BUILD.md](BUILD.md).
Link-time optimization (LTO) combines Rust and native inputs before machine-code
generation. Control-flow integrity (CFI) checks selected indirect calls.
Compiler versions and matching Rust components are checked by the build driver;
full compiler versions are not duplicated in package dependency constraints.

## Distribution inputs

| Recipe | Build dependencies | Expected baseline | Check dependencies |
| --- | --- | --- | --- |
| Arch PKGBUILD | clang, llvm, lld, polly, rust, rust-src, python, git, zlib | base and base-devel, including GCC/C++ headers, binutils, pkgconf, fakeroot, file/archive utilities and system license texts | libsodium, libc++ and libc++abi |
| Fedora spec | clang, clang-tools-extra, llvm, lld, polly, rust, cargo, clippy, rustfmt, rust-src, Python 3.11+, git, gcc, gcc-c++, glibc-devel, libstdc++-devel, glibc-common, libz and redhat-rpm-config | RPM/rpmbuild; archive and file utilities are supplied by the declared packaging/compiler dependency closure | libsodium, libcxx-devel and libcxxabi-devel with tests enabled |
| Gentoo ebuild | Rust with clippy/rustfmt/rust-src, Clang with extra tools, LLVM/LLD/Polly selected through llvm-r2, Python through python-any-r1, Git, zlib and GCC with cxx | Portage and the system set; the declared Gentoo master repository supplies license texts | libsodium and matching libc++/libc++abi when the test USE flag is enabled |
| debian/control | debhelper-compat 13, Python 3.11+, git and zlib1g | Essential packages plus build-essential and its C/C++ toolchain and dpkg-dev dependency closure | libsodium-dev, libc++-dev and libc++abi-dev unless nocheck is selected |

Arch's base/base-devel metadata and Debian's installed
`/usr/share/doc/build-essential/list` and `essential-packages-list` identify the
baseline sets. Libraries required by a declared compiler or packaging package
are supplied through that package's dependency closure.

Gentoo uses llvm-r2 to select a matching compiler/linker slot and set the build
PATH. Clang's extra USE flag supplies clang-format. The compiler's Polly plugin
is discovered independently for native compilation and the combined-LTO link.

## Debian compiler inputs

The Debian recipe selects the upstream LLVM and Rust installations identified
by [official-toolchain.json](../packaging/official-toolchain.json). Provide the
verified release archives outside the package build, including matching Cargo,
Clippy, Rustfmt, host std and rust-src, then set their installed prefixes:

```sh
export IRRALLOC_LLVM_ROOT=/path/to/official/llvm-23.1.6
export IRRALLOC_RUST_ROOT="$(rustup run 1.100.1 rustc --print sysroot)"
python3 packaging/official_toolchain.py
```

The recipe checks executable/source hashes, resource headers, host std and
loader dependencies. Its package manager supplies the remaining dependencies
listed above. It performs no compiler downloads or Rustup installation.

## Source and runtime inputs

Cargo runs offline. The eighteen active Rust crates are frozen local sources;
`core`, Rust's fundamental library, and `compiler_builtins`, its low-level
runtime helpers, are rebuilt from matching rust-src. The retained Rust
notices are in the checkout, so an installed rust-docs component is unnecessary.
See [DEPENDENCIES.md](DEPENDENCIES.md) and
[DISTRIBUTION_LICENSES.md](DISTRIBUTION_LICENSES.md).

The allocator uses glibc and libstdc++ with their system-runtime dependencies.
RPM and Debian derive additional runtime requirements from the final ELF.
libsodium is an independent test oracle, not an allocator runtime dependency.
No compiler installation is bundled in the allocator package.

## Lightweight package checks

[smoke.py](../packaging/smoke.py) compiles three small consumers, runs four
programs, invokes pkgconf three times and performs six ELF inspections. It also
checks the installed header and retained notice hashes. Each command and the
whole run have recorded durations; individual subprocesses have a 30-second
limit. It does not rebuild the allocator or invoke native suites or a matrix.

The checker needs Clang/Clang++, GCC, pkgconf and GNU binutils. Arch base-devel
provides GCC/pkgconf/binutils. Debian build-essential supplies GCC/binutils;
install pkgconf for the checker. Fedora needs pkgconf-pkg-config, and Gentoo
needs dev-util/pkgconf. These are check-tool dependencies, not allocator runtime
requirements. Package construction and dependency installation are separate
operations from this checker.

## Full check hooks

Arch check(), Fedora %check, Debian override_dh_auto_test and Gentoo src_test()
invoke packaging/check.py. It runs development formatting/compiler/graph
checks, integer oracles, the exact package-build suites, the nineteen-profile
native matrix, libc++ production/optimized-UB profiles, and optimized UB without
global C++ replacements. The matrix includes LTO/CFI and optimization probes;
terminal native and Rust CFI reports are checked before completion is recorded.
Source archives run the applicable development checks without unavailable Git
history audits. Miri runs the bookkeeping model; benchmarks measure selected workloads.

makepkg --nocheck, rpmbuild --without tests, the Debian nocheck profile, or an
unset Gentoo test USE flag omit those hooks for local package construction.
The lightweight consumer checker remains a separate command.
