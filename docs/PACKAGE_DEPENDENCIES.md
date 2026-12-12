# Package dependencies by phase

Use the recipe's build dependencies and the [pinned compiler versions](BUILD.md#prerequisites).
The package manager supplies native tooling and libraries. Cargo uses the local
frozen graph. A package smoke check has its own consumer tool requirements.

| Recipe | Build inputs | Full-check additions |
| --- | --- | --- |
| [Arch PKGBUILD](../PKGBUILD) | `clang`, `llvm`, `lld`, `polly`, `rust`, `rust-src`, `python`, `git`, `zlib`, on `base` and `base-devel` | `libsodium`, `libc++`, `libc++abi` |
| [Fedora spec](../packaging/fedora/irralloc.spec) | `rpm-build`, `redhat-rpm-config`, `python3` 3.11+, `git`, Clang/extra tools, LLVM/LLD/Polly, Rust/Cargo/Clippy/Rustfmt/rust-src, GCC/G++, glibc development/common, libstdc++ development and libz | `libsodium`, `libcxx-devel`, `libcxxabi-devel` |
| [Gentoo ebuild](../packaging/gentoo/dev-libs/irralloc/irralloc-9999.ebuild) | Portage, Rust with clippy/rustfmt/rust-src, Clang with extra tools, LLVM/LLD/Polly through `llvm-r2`, Python through `python-any-r1`, Git, zlib and GCC with `cxx` | libsodium and slot-matched libc++/libc++abi with the `test` USE flag |
| [Debian control](../debian/control) | Essential and build-essential, debhelper compatibility level 13, Python 3.11+, Git, `zlib1g` and the separately provisioned compilers below | `libsodium-dev`, `libc++-dev`, `libc++abi-dev` unless `nocheck` is selected |

Base packaging environments provide their normal archive, file and compiler
utilities. Gentoo also resolves native license texts from the declared master
repository. Polly discovery runs separately for native compilation and final
link, including when a distribution packages it separately.

## Debian compiler inputs

Install the upstream LLVM and Rust archives identified by
[official-toolchain.json](../packaging/official-toolchain.json). Use verified
archives and matching Cargo, Clippy, Rustfmt, host std and rust-src. Set their
installed prefixes in the build environment:

```sh
export IRRALLOC_LLVM_ROOT=/path/to/official/llvm-23.1.7
export IRRALLOC_RUST_ROOT="$(rustup run 1.100.1 rustc --print sysroot)"
python3 packaging/official_toolchain.py
```

The selector checks executable and source hashes, resource headers, host std
and loader dependencies. Tool installation happens before package construction.
The recipe performs no compiler download or Rustup setup.

## Runtime payload

The allocator package includes the built DSO, header, pkg-config metadata and
notices. Runtime dependencies follow the selected native ELF. The default
uses glibc and libstdc++ with their system dependencies. The eighteen local
Rust crates and rebuilt `core` and `compiler_builtins` inputs are accounted for
in the notices. An installed rust-docs component is unnecessary. libsodium
is used as an independent validation oracle.
[Local dependency graph](DEPENDENCIES.md) · [Distribution inventory](DISTRIBUTION_LICENSES.md)

## Test and smoke dependencies

Each recipe's full check invokes [packaging/check.py](../packaging/check.py).
It uses the exact package build, the nineteen-profile matrix, libc++
production/optimized-UB and a global C++ replacement-disabled profile.
It checks terminal native and Rust CFI records. Source archives use source
checks without Git-history audits. The `--nocheck`, `--without tests`,
Debian `nocheck` and Gentoo test USE switches control the corresponding hook.
[Coverage and boundaries](VERIFICATION.md)

The [installed-package checker](../packaging/smoke.py) needs Clang/Clang++, GCC,
pkgconf and GNU binutils. Arch base-devel includes GCC/pkgconf/binutils.
Debian build-essential supplies GCC/binutils, with pkgconf installed separately.
Fedora uses `pkgconf-pkg-config` and Gentoo uses `dev-util/pkgconf`.
The checker compiles three small consumers, runs four programs, invokes
pkgconf three times and performs six ELF inspections. It checks header and
notice hashes, with a 30-second limit per subprocess.
[Smoke commands](DISTRO_PACKAGES.md#verify-what-installed)
