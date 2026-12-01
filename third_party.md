# Third-party source and runtime licenses

irralloc was forked from the GlassROM fork of hardened_malloc. The root
[LICENSE](LICENSE) covers project-owned work and retains the inherited GlassROM
and GrapheneOS copyright notices.

Vendored repositories retain their own copyright and license files.
License expressions use `OR` for alternatives and `AND` for terms that apply
together. The selected alternative does not remove conjunctive obligations.
Link-time optimization (LTO) combines compiler inputs before machine-code
generation. `no_std` denotes Rust runtime code without the Rust standard library.

New imports and updates follow the [license selection policy](docs/LICENSING.md).
The [distribution inventory](docs/DISTRIBUTION_LICENSES.md) separates compiled
inputs, system runtimes, build tools and source-only material. Arch packages
install a component and notice-hash inventory alongside the license texts.

The vendored [Cloudflare security-audit skill](vendor/security-audit-skill/skills/security-audit/SKILL.md)
is MIT-licensed review tooling. Its [license](vendor/security-audit-skill/LICENSE)
and [source ledger](vendor/SECURITY_AUDIT_SKILL.json) are retained; it is
not compiled or linked into irralloc.

## Active local crates

| Crate | Version | License texts |
| --- | --- | --- |
| strength_reduce | 0.2.4 | [MIT](vendor/strength-reduce/LICENSE-MIT), [Apache-2.0](vendor/strength-reduce/LICENSE-APACHE) |
| chacha20 | 0.10.2 | [MIT](vendor/stream-ciphers/chacha20/LICENSE-MIT), [Apache-2.0](vendor/stream-ciphers/chacha20/LICENSE-APACHE) |
| rand_core | 0.10.1 | [MIT](vendor/rand-core/LICENSE-MIT), [Apache-2.0](vendor/rand-core/LICENSE-APACHE), [copyright](vendor/rand-core/COPYRIGHT) |
| cfg-if | 1.0.5 | [MIT](vendor/cfg-if/LICENSE-MIT), [Apache-2.0](vendor/cfg-if/LICENSE-APACHE) |
| zeroize | 1.9.2 | [MIT](vendor/rustcrypto-utils/zeroize/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/zeroize/LICENSE-APACHE) |
| inout | 0.2.6 | [MIT](vendor/rustcrypto-utils/inout/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/inout/LICENSE-APACHE) |
| block-buffer | 0.12.1 | [MIT](vendor/rustcrypto-utils/block-buffer/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/block-buffer/LICENSE-APACHE) |
| ctutils | 0.4.8 | [MIT](vendor/rustcrypto-utils/ctutils/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/ctutils/LICENSE-APACHE) |
| cmov | 0.5.4 | [MIT](vendor/rustcrypto-utils/cmov/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/cmov/LICENSE-APACHE) |
| chacha20poly1305 | 0.11.0 | [MIT](vendor/aeads/chacha20poly1305/LICENSE-MIT), [Apache-2.0](vendor/aeads/chacha20poly1305/LICENSE-APACHE) |
| aead | 0.6.1 | [MIT](vendor/crypto-traits/aead/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/aead/LICENSE-APACHE) |
| cipher | 0.5.2 | [MIT](vendor/crypto-traits/cipher/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/cipher/LICENSE-APACHE) |
| crypto-common | 0.2.2 | [MIT](vendor/crypto-traits/crypto-common/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/crypto-common/LICENSE-APACHE) |
| universal-hash | 0.6.1 | [MIT](vendor/crypto-traits/universal-hash/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/universal-hash/LICENSE-APACHE) |
| poly1305 | 0.9.1 | [MIT](vendor/universal-hashes/poly1305/LICENSE-MIT), [Apache-2.0](vendor/universal-hashes/poly1305/LICENSE-APACHE) |
| hybrid-array | 0.4.15 | [MIT](vendor/hybrid-array/LICENSE-MIT), [Apache-2.0](vendor/hybrid-array/LICENSE-APACHE) |
| typenum | 1.20.1 | [MIT](vendor/typenum/LICENSE-MIT), [Apache-2.0](vendor/typenum/LICENSE-APACHE) |
| irralloc-siphash | 0.1.0 | [MIT](vendor/irralloc-siphash/LICENSE-MIT), [Apache-2.0](vendor/irralloc-siphash/LICENSE-APACHE), [attribution](vendor/irralloc-siphash/COPYRIGHT) |

Each active crate declares MIT OR Apache-2.0 licensing, in either order. MIT is
the selected alternative under the dependency policy. The selected revisions
and maintained software-only backend patches are in
[vendor/PROVENANCE.json](vendor/PROVENANCE.json).
[DEPENDENCIES.md](docs/DEPENDENCIES.md) identifies compiled features and policy.

Complete vendor trees retain inactive sibling crates and their original
notices. This includes cpufeatures source, which is outside all active graphs.
The Rust libc crate is absent from the graph and source imports. Source presence
does not imply that a sibling crate is compiled or linked into irralloc.

## Rebuilt Rust runtime

The build compiles core and pure-Rust compiler_builtins from matching installed
Rust sources outside vendor/.

| Runtime source | Upstream declaration | Retained selection |
| --- | --- | --- |
| core | MIT OR Apache-2.0 | MIT, plus the separate Unicode data terms |
| stdarch/core_arch | MIT OR Apache-2.0 | MIT |
| portable-simd/core_simd | MIT OR Apache-2.0 | MIT |
| core Unicode data | Unicode-3.0 exception in Rust's library copyright inventory | Unicode-3.0 |
| compiler_builtins | MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0) | MIT AND (Apache-2.0 WITH LLVM-exception) |

Matching [MIT](packaging/rust-notices/MIT.txt),
[Apache-2.0](packaging/rust-notices/Apache-2.0.txt),
[LLVM exception](packaging/rust-notices/LLVM-exception.txt) and
[Unicode-3.0](packaging/rust-notices/Unicode-3.0.txt) texts are retained with
the [library copyright inventory](packaging/rust-notices/COPYRIGHT-library.html)
and [compiler/file provenance](packaging/rust-notices/PROVENANCE.json).
The compiler_builtins conjunction remains applicable when MIT is selected for
its final alternative. This runtime declaration accounts for the Apache/LLVM
terms retained by the package.

The [notice installer](packaging/install_licenses.py) also copies the selected
Rust source distribution's compiler-builtins, stdarch and portable-simd license
files. It records component declarations and notice hashes in
`usr/share/licenses/irralloc/installed-notices.json`. The inventory identifies
matching manifests, notices and source-file exceptions. These records cover
compiled inputs, including code that LTO may discard. The full library copyright
inventory also describes std and target-specific components outside this build.

## Native headers and system libraries

System libc and threading interfaces are runtime dependencies through native
foreign-function interfaces (FFI). The C++ compiler selects libstdc++ or libc++
and its application binary interface (ABI) and unwinding runtime.
These system implementations are separate from Rust bindings crates.

| Upstream component | Runtime/header terms | Relationship to irralloc |
| --- | --- | --- |
| glibc | LGPL-2.1-or-later, with individual source notices and exceptions | Native libc/threading interfaces, headers and startup inputs; shared implementations are supplied by the system |
| Linux userspace API headers | File-specific SPDX notices, including GPL-2.0 WITH Linux-syscall-note | Syscall and ABI fixture inputs, including asm/unistd.h through sys/syscall.h; kernel implementation code is outside the package |
| GCC libstdc++, ABI support, libgcc and GCC startup inputs | GPL-3.0-or-later WITH GCC-exception-3.1, with individual provider notices | Default C++ headers/runtime and compiler-selected startup/unwinding inputs |
| LLVM libc++ and libc++abi | Apache-2.0 WITH LLVM-exception, with retained upstream notices | Optional C++ library selection |
| LLVM libunwind | Apache-2.0 WITH LLVM-exception, with retained upstream notices | Optional unwinding provider from the LLVM distribution |
| Standalone libunwind supplied by Arch | MIT, with its upstream COPYING notice | Separate upstream implementation; identify the provider actually resolved by the loader |

The package installer includes GNU system-license references: GPL-3.0-or-later,
GCC Runtime Library Exception 3.1 and LGPL-2.1-or-later. It obtains these from
the selected distribution: Arch `licenses`/`gcc`, Fedora package license files,
Debian common-license/GCC copyright files, or the Gentoo repository's license
directory. These providers supply notices to the installer. Header and startup
code can
contribute to an executable separately from shared-library dependencies.

Each built binary's Executable and Linkable Format (ELF) `DT_NEEDED` entries,
loader resolution and selected link inputs identify its runtime providers.
Bundled implementations retain their providers' license files, copyright notices
and exceptions. The default Arch package declares its shared system runtimes as
dependencies and
includes no runtime-library bundle. System package documentation can carry
additional terms, such as GFDL, independently of runtime code.

## Build, verification and packaging tools

| Tool or upstream project | Main declared terms | Use |
| --- | --- | --- |
| Clang, LLVM, LLD and Polly | Apache-2.0 WITH LLVM-exception | Native compilation, combined full LTO, optimization and binary inspection |
| zlib and Fedora's zlib-ng-compat provider | Zlib | Compiler libz dependency, outside the allocator link inputs and runtime package. |
| LLVM compiler-rt | Apache-2.0 WITH LLVM-exception | Compiler-provided runtime sources/libraries; the rebuilt Rust compiler_builtins path leaves its optional C implementation disabled |
| Rust compiler, Cargo, Clippy and Rustfmt | MIT OR Apache-2.0 for project sources, with component-specific exceptions and third-party notices | Rust compilation, dependency resolution, checks and formatting |
| Python | PSF-2.0, with BeOpen, CNRI, CWI and third-party notices in its LICENSE.txt | Build, verification and packaging scripts |
| Git | GPL-2.0-only as declared by the Arch package, with individual file notices | Source observations, imported history and development checks |
| GNU GCC and binutils utilities | GPL-3.0-or-later for the compiler and utilities such as strip; components and documentation retain their own terms | External-consumer checks, compiler-selected native inputs and makepkg stripping |
| Bash, GNU coreutils and fakeroot | GPL-3.0-or-later; documentation retains its own terms | Package execution, installation and archive ownership metadata |
| makepkg from pacman | GPL-2.0-or-later | Arch package creation |
| pkgconf | ISC | Installed-consumer pkg-config metadata checks |
| libsodium | ISC, with its upstream copyright notice | Independent SipHash verification oracle; outside the allocator's link graph |
| Kani | MIT OR Apache-2.0 with separate terms for bundled tools | Standalone Rust proofs |
| Loom | MIT with separate terms for dependencies | Standalone tests of bounded concurrency schedules |

Tool executables are supplied by their own distributions and are outside the
irralloc source and binary packages. Rust toolchain `COPYRIGHT.html`, Cargo
`LICENSE-THIRD-PARTY` and LLVM component `LICENSE` files retain additional
third-party terms; the LLVM license file also retains its legacy NCSA text.
The retained Rust `COPYRIGHT-library.html` covers the library sources rather
than the complete compiler/tool distribution. Redistribution remains subject to
the toolchain or image providers' applicable notices.

Build records identify the runtime and tool versions used. A complete
operating-system image has additional components and license obligations.

## Exported interpreter documentation

`tests/record_miri.py` copies the Miri README from the checksum-verified signed
toolchain component when exporting interpreter evidence. The export retains its
original MIT and Apache-2.0 license files alongside the documentation and records
their archive and file hashes. MIT is the selected alternative. Exported
documentation is outside the allocator's frozen dependency graph and binary
package.
