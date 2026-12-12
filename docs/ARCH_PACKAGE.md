# Build the Arch Linux package

Run `makepkg` from the complete irralloc source tree containing
[PKGBUILD](../PKGBUILD). The recipe uses the files in that tree and fetches no
sources or Cargo dependencies. If the default build directory would overlap
the allocator's `src/`, the recipe uses `builds/makepkg`. An explicitly
separate `BUILDDIR` is retained.

```sh
makepkg --cleanbuild
```

Use matching Clang, LLVM, LLD, Polly and Rust tools from the Arch packages
or an equivalent provisioned build environment. Cargo, Clippy and Rustfmt
come with the selected Rust package. Install matching rust-src. Git, Python
and zlib are build requirements. The ordinary packaging environment includes
the `base` and `base-devel` tooling. The test hook also needs libsodium,
libc++ and libc++abi. See the [compiler pins](BUILD.md#prerequisites) and
[package dependency inventory](PACKAGE_DEPENDENCIES.md).

## What the recipe builds and checks

The package uses the compiler baseline CPU, a fresh Rust layout seed,
combined full link-time optimization and the production check profile.
`!lto` and `!buildflags` leave the mandatory compiler flags with the
allocator driver. The driver strips the production library. Normal makepkg
stripping remains enabled, with no separate debug package.

When enabled, `check()` calls [packaging/check.py](../packaging/check.py).
It checks the package build, the nineteen-profile native matrix, libc++
production and optimized-UB profiles, and optimized UB with global C++
replacements disabled. Use `makepkg --nocheck` to skip the hook. An installed-package smoke test is a
separate check. [Verification boundaries](VERIFICATION.md)

The driver discovers Arch's separately packaged Polly plugin for native
compilation and the combined link, and records the plugin identity. Native
IR follows the LLVM triple in the selected Rust target specification,
including packaged `x86_64-pc-linux-gnu` where applicable.
[Build tool selection](BUILD.md)

## What installation changes

The package installs `/usr/lib/libirralloc.so`, `/usr/include/irralloc.h`,
pkg-config metadata, startup instructions and the retained notice inventory.
Applications opt in through linking or startup preload. The recipe leaves
system-wide preload configuration to the administrator. libc and the C++
runtimes remain external dependencies. [Startup requirements](CONTRACT.md) ·
[Installed notices](DISTRIBUTION_LICENSES.md)
