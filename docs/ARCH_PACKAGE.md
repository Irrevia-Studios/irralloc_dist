# Building the Arch Linux package

irralloc packages install the allocator shared library, public header,
pkg-config metadata and required notices. Applications select the library
by linking or startup preload. Full link-time optimization (LTO) combines
the Rust and native inputs in the dynamically linked shared object (DSO).

Run `makepkg` as an ordinary user from the complete source tree containing
`PKGBUILD`. The recipe reads that tree and uses an output directory under
`builds/makepkg` when makepkg's default would otherwise reuse the allocator's
own `src/` directory. An explicitly configured separate `BUILDDIR` is retained.
Distribute the complete source tree with the recipe; a source package containing
only PKGBUILD is insufficient.

```sh
makepkg --cleanbuild
```

The recipe downloads no sources or Cargo dependencies. Its active crates and
build scripts are already in the source tree. Pacman supplies external build
tools under its normal package/signature policy. Build dependencies are
`clang`, `llvm`, `lld`, `polly`, `rust`, `rust-src`, `python`, `git` and `zlib`.
The Rust package supplies Cargo, Clippy and Rustfmt; `clang` supplies
clang-format. Git supplies the build's source observations. GCC, binutils,
pkgconf, fakeroot and the other ordinary packaging utilities are supplied by
`base` and `base-devel`. `checkdepends` adds `libsodium` for the independent
SipHash comparison; it is not linked into the allocator.

Compiler versions are maintained centrally by the project tool selection and
[BUILD.md](BUILD.md), rather than duplicated in package dependency constraints.
Use the documented versions with matching Rust components from the Arch packages.
Select the package-installed tools on PATH in a clean build environment.
Matching runtime license texts and copyright notices are retained under
`packaging/rust-notices`, with compiler provenance and file hashes. Packaging
does not require an installed Rust documentation component. Builds do not
install missing components automatically.
The [distribution inventory](DISTRIBUTION_LICENSES.md) explains the conjunctive
compiler_builtins terms, core's Unicode exception and the separate native system
license references installed with the package.

The maintainer or builder must supply a clean build environment as described in
[BUILD.md](BUILD.md), with the intended tools on `PATH` and unrelated compiler,
Rust and `CONFIG_*` overrides unset. Entering a chroot must establish paths for
that chroot; the recipe does not repair inherited host paths or sanitize the
caller's environment.

The package uses the compiler baseline CPU.
Rust layout randomization gets a fresh build seed. Production disables Rust
UB/debug instrumentation while retaining overflow checks, native traps,
C++ assertions, CFI/CET instrumentation and combined full LTO. The makepkg
`!lto`/`!buildflags` options leave the driver's mandatory compiler policy in
control; full LTO remains enabled in the driver. The driver strips the production
library, and makepkg's normal stripping remains enabled. No debug package is
created.

Arch's separate Polly library is loaded for both native compilation and the
LLD optimization pipeline. The build records the selected plugin and hash.
Native IR follows the selected Rust target's LLVM triple. This includes the
`x86_64-pc-linux-gnu` spelling used by packaged Rust and Clang.
Fatal warnings remain enabled.

`check()` runs the production native verifier, focused review, compatibility
and detected-runtime fixtures, followed by the independent SipHash comparison.
The full configuration matrix is a separate
repository validation. The package contains the public DSO, C/C++ header,
pkg-config metadata, startup-use notes, source pins and applicable dependency
and rebuilt-runtime license texts. Private fixture symbols and build products
are outside the package. System libc/C++ runtimes are package dependencies.

## Startup use

The package opts applications in through linking or startup preload. It does
not install a system-wide preload configuration. See
[BUILD.md](BUILD.md), [CONTRACT.md](CONTRACT.md) and
[HARDENING.md](HARDENING.md) for the runtime requirements and limits.
