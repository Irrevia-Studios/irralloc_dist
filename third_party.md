# Third-party notices and source provenance

The root [LICENSE](LICENSE) covers project-owned code and retains inherited
copyright attribution. irralloc was forked from the GlassROM fork of
hardened_malloc. Each vendored component retains its original notices.
This catalog identifies the code, tools and documents that the build,
package or verification uses.

## Active local crates

| Crate | Version | License texts |
| --- | --- | --- |
| strength_reduce | 0.2.4 | [MIT](vendor/strength-reduce/LICENSE-MIT), [Apache-2.0](vendor/strength-reduce/LICENSE-APACHE) |
| chacha20 | 0.10.2 | [MIT](vendor/stream-ciphers/chacha20/LICENSE-MIT), [Apache-2.0](vendor/stream-ciphers/chacha20/LICENSE-APACHE) |
| rand_core | 0.10.1 | [MIT](vendor/rand-core/LICENSE-MIT), [Apache-2.0](vendor/rand-core/LICENSE-APACHE), [copyright](vendor/rand-core/COPYRIGHT) |
| cfg-if | 1.0.5 | [MIT](vendor/cfg-if/LICENSE-MIT), [Apache-2.0](vendor/cfg-if/LICENSE-APACHE) |
| zeroize | 1.9.2 | [MIT](vendor/rustcrypto-utils/zeroize/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/zeroize/LICENSE-APACHE) |
| inout | 0.2.6 | [MIT](vendor/rustcrypto-utils/inout/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/inout/LICENSE-APACHE) |
| block-buffer | 0.12.3 | [MIT](vendor/rustcrypto-utils/block-buffer/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/block-buffer/LICENSE-APACHE) |
| ctutils | 0.4.9 | [MIT](vendor/rustcrypto-utils/ctutils/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/ctutils/LICENSE-APACHE) |
| cmov | 0.5.4 | [MIT](vendor/rustcrypto-utils/cmov/LICENSE-MIT), [Apache-2.0](vendor/rustcrypto-utils/cmov/LICENSE-APACHE) |
| chacha20poly1305 | 0.11.0 | [MIT](vendor/aeads/chacha20poly1305/LICENSE-MIT), [Apache-2.0](vendor/aeads/chacha20poly1305/LICENSE-APACHE) |
| aead | 0.6.1 | [MIT](vendor/crypto-traits/aead/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/aead/LICENSE-APACHE) |
| cipher | 0.5.2 | [MIT](vendor/crypto-traits/cipher/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/cipher/LICENSE-APACHE) |
| crypto-common | 0.2.2 | [MIT](vendor/crypto-traits/crypto-common/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/crypto-common/LICENSE-APACHE) |
| universal-hash | 0.6.1 | [MIT](vendor/crypto-traits/universal-hash/LICENSE-MIT), [Apache-2.0](vendor/crypto-traits/universal-hash/LICENSE-APACHE) |
| poly1305 | 0.9.1 | [MIT](vendor/universal-hashes/poly1305/LICENSE-MIT), [Apache-2.0](vendor/universal-hashes/poly1305/LICENSE-APACHE) |
| hybrid-array | 0.4.16 | [MIT](vendor/hybrid-array/LICENSE-MIT), [Apache-2.0](vendor/hybrid-array/LICENSE-APACHE) |
| typenum | 1.20.1 | [MIT](vendor/typenum/LICENSE-MIT), [Apache-2.0](vendor/typenum/LICENSE-APACHE) |
| irralloc-siphash | 0.1.0 | [MIT](vendor/irralloc-siphash/LICENSE-MIT), [Apache-2.0](vendor/irralloc-siphash/LICENSE-APACHE), [attribution](vendor/irralloc-siphash/COPYRIGHT) |

The active crates declare MIT OR Apache-2.0, and the project selects MIT.
Complete source subtrees also retain inactive sibling crates and their
notices. In particular the cpufeatures source is present outside the
active graphs. The Rust libc crate is outside the source imports and
graphs. [Revisions and maintained deltas](vendor/PROVENANCE.json) ·
[Resolved graph](docs/DEPENDENCIES.md)

## Rebuilt Rust runtime

| Runtime source | Upstream declaration | Retained selection |
| --- | --- | --- |
| core | MIT OR Apache-2.0 | MIT, plus the separate Unicode data terms |
| stdarch/core_arch | MIT OR Apache-2.0 | MIT |
| portable-simd/core_simd | MIT OR Apache-2.0 | MIT |
| core Unicode data | Unicode-3.0 exception in Rust's library copyright inventory | Unicode-3.0 |
| compiler_builtins | MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0) | MIT AND (Apache-2.0 WITH LLVM-exception) |

The build compiles these inputs from matching installed rust-src into the
native link. The package retains [MIT](packaging/rust-notices/MIT.txt),
[Apache-2.0](packaging/rust-notices/Apache-2.0.txt),
[LLVM exception](packaging/rust-notices/LLVM-exception.txt) and
[Unicode-3.0](packaging/rust-notices/Unicode-3.0.txt) texts with the
[library copyright inventory](packaging/rust-notices/COPYRIGHT-library.html)
and [compiler and file provenance](packaging/rust-notices/PROVENANCE.json).
The `compiler_builtins` conjunctive terms still apply when MIT is selected
for the final alternative. The [notice installer](packaging/install_licenses.py)
copies the compiler-builtins, stdarch and portable-simd license files and
records the exact source declarations and notice hashes. The library
copyright inventory includes std and target-specific material beyond the
compiled inputs. [Package inventory](docs/DISTRIBUTION_LICENSES.md)

## Native headers and system libraries

| Upstream component | Runtime/header terms | Relationship to irralloc |
| --- | --- | --- |
| glibc | LGPL-2.1-or-later, with individual source notices and exceptions | Native libc/threading interfaces, headers and startup inputs; shared implementations are supplied by the system |
| Linux userspace API headers | File-specific SPDX notices, including GPL-2.0 WITH Linux-syscall-note | Syscall and ABI fixture inputs, including asm/unistd.h through sys/syscall.h; kernel implementation code is outside the package |
| GCC libstdc++, ABI support, libgcc and GCC startup inputs | GPL-3.0-or-later WITH GCC-exception-3.1, with individual provider notices | Default C++ headers/runtime and compiler-selected startup/unwinding inputs |
| LLVM libc++ and libc++abi | Apache-2.0 WITH LLVM-exception, with retained upstream notices | Optional C++ library selection |
| LLVM libunwind | Apache-2.0 WITH LLVM-exception, with retained upstream notices | Optional unwinding provider from the LLVM distribution |
| Standalone libunwind supplied by Arch | MIT, with its upstream COPYING notice | Separate upstream implementation; identify the provider actually resolved by the loader |

Find retained GNU system-license references with the installed notices.
The [installer](packaging/install_licenses.py) gets them from the selected
Arch, Fedora, Debian-family or Gentoo license source. The ELF dependencies,
loader resolution and selected link inputs identify the actual libc, C++
and unwind providers. The default packages use shared system runtimes.
Header and startup inputs can contribute code independently of those
shared libraries. Bundling a system implementation requires accounting
for its notices and exceptions as well. Some system documentation carries
separate terms.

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

The providers' tool distributions supply the executables and retain their
component-specific notices. Inspect Rust's `COPYRIGHT.html`, Cargo's
`LICENSE-THIRD-PARTY` and LLVM component licenses when distributing the
toolchain itself. LLVM also retains legacy NCSA text. The project's
`COPYRIGHT-library.html` covers the relevant Rust library material.
Complete build images require their own component inventory.

## Review tooling and interpreter exports

The vendored Cloudflare security-audit skill is MIT-licensed source review
tooling outside the allocator link graph. Its [license](vendor/security-audit-skill/LICENSE)
and [provenance](vendor/SECURITY_AUDIT_SKILL.json) accompany it.
[record_miri.py](tests/record_miri.py) exports the Miri README from the
checksum-verified signed component with adjacent MIT and Apache-2.0 texts.
The exporter selects MIT and records the archive and retained file hashes.
The export is separate from the allocator graph and binary packages.

[Dependency license policy](docs/LICENSING.md) · [Trademark notice](trademarks.md)
