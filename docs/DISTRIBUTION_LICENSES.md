# Distribution source and license inventory

The [third-party catalog](../third_party.md) lists the eighteen active local
crates and their exact license files. This inventory adds the rebuilt Rust
runtime, native header/startup inputs and source-only material. The inventory
covers compiled inputs, including code that optimization may discard.
The dynamically linked shared object (DSO) uses link-time optimization (LTO) to
combine its Rust and native inputs. `no_std` denotes Rust runtime code that does
not depend on the Rust standard library. The table's license expressions use
`OR` for alternatives and `AND` for terms that apply together.

## Public library package

| Component | Declared terms and retained selection | Distribution record |
| --- | --- | --- |
| Project-owned allocator, adapters, header and packaging | MIT | Root LICENSE, including retained upstream attribution |
| Eighteen active vendored Rust crates | MIT OR Apache-2.0, selecting MIT | Every crate's license files, applicable COPYRIGHT files, source pins and maintained patch ledger |
| Rebuilt Rust core, stdarch/core_arch and portable-simd/core_simd | MIT OR Apache-2.0, selecting MIT | Matching Rust license texts, library copyright inventory and component licenses |
| Core Unicode data | Unicode-3.0 | Matching Unicode text and the explicit core Unicode exception in Rust's copyright inventory |
| Rebuilt compiler_builtins | MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0); selecting MIT for the last alternative retains MIT AND (Apache-2.0 WITH LLVM-exception) | Complete compiler-builtins/LICENSE.txt plus matching MIT, Apache and LLVM-exception texts |
| GCC C++ headers and compiler-selected startup/runtime inputs | GPL-3.0-or-later WITH GCC-exception-3.1 | System license references, with the runtime exception preserved; shared implementations remain external |
| glibc headers and startup inputs | LGPL-2.1-or-later, with individual notices and exceptions | Separate system boundary; no libc implementation source or shared library is bundled |

`core_sysroot.py` compiles `core` and `compiler_builtins` directly from matching
installed Rust sources. The pinned compiler_builtins manifest is version
0.1.160. Its conjunctive declaration accounts for the Apache terms with the
LLVM exception in the package metadata. The build uses the pure-Rust builtins
path.

Core's manifest declaration does not replace the Unicode data exception in
Rust's library copyright inventory. The package retains that input's notice
alongside the matching Rust library notices.

The default license directory is `/usr/share/licenses/irralloc`; the installer
can select a distribution-specific destination. `installed-notices.json` records
component versions, manifest hashes, declared and selected terms, and hashes
for every installed notice. Matching notices from the official Rust compiler are
retained in `packaging/rust-notices`, with their compiler provenance and file
hashes. These records identify the selected compiler notices. Packaging performs
no license downloads and rejects changed active crate/runtime declarations or
mismatched notice provenance for review. The complete Rust library copyright
inventory also describes std and target-specific material outside this no_std
build; its presence does not mean that material is linked.

## Separately installed libraries and tools

| Component | Source/provider terms to retain if distributed | Current relationship |
| --- | --- | --- |
| glibc runtime | LGPL-2.1-or-later, with individual source notices and exceptions | Shared runtime dependency; not bundled |
| libstdc++, its ABI support and libgcc | GPL-3.0-or-later WITH GCC-exception-3.1, with provider notices | Default C++ and unwinding runtime dependencies; not bundled |
| LLVM libc++ and libc++abi | Apache-2.0 WITH LLVM-exception and retained individual upstream notices | Optional C++ runtime selection; outside the default package profile |
| Unwinding provider | LLVM libunwind uses Apache-2.0 WITH LLVM-exception; Arch's standalone libunwind package declares MIT | The resolved provider determines the applicable component notices. |

`system-reference/` retains the native header/startup and linked-library license
texts. It contains no system runtime binaries. Each binary's `DT_NEEDED`
entries and selected link inputs identify its
providers in the Executable and Linkable Format (ELF). Separately installed
build tools and test oracles are cataloged in [third_party.md](../third_party.md).

## Complete source distribution

All retained vendor trees, including inactive sibling crates, carry their
original licenses, notices and provenance. Their source is distributed
even when it is excluded from every allocator build. The selected-source
SipHash adaptation also retains its upstream attribution and local change
record.

The vendored Cloudflare security-audit skill is MIT-licensed source-only review
tooling. Miri documentation copied by the evidence exporter retains adjacent MIT
and Apache license files, with MIT selected. Review tooling and exported
documentation are outside the allocator link graph. Downloaded
OS/libc reference trees and installed compiler distributions are outside the
allocator source tree and package.

A compiler image, runtime bundle or additional source distribution needs its
own complete input inventory.
