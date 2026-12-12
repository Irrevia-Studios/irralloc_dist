# License inventory by shipped input

Use the installed notice inventory to review a particular build. It identifies
compiled inputs, including code discarded by link-time optimization, and the
separate native runtime boundary. `OR` permits an alternative. `AND` keeps
the listed obligations together.

## Native library package

| Component | Declared terms and retained selection | Distribution record |
| --- | --- | --- |
| Project-owned allocator, adapters, header and packaging | MIT | Root LICENSE, including retained upstream attribution |
| Eighteen active vendored Rust crates | MIT OR Apache-2.0, selecting MIT | Every crate's license files, applicable COPYRIGHT files, source pins and maintained patch ledger |
| Rebuilt Rust core, stdarch/core_arch and portable-simd/core_simd | MIT OR Apache-2.0, selecting MIT | Matching Rust license texts, library copyright inventory and component licenses |
| Core Unicode data | Unicode-3.0 | Matching Unicode text and the explicit core Unicode exception in Rust's copyright inventory |
| Rebuilt compiler_builtins | MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0); selecting MIT for the last alternative retains MIT AND (Apache-2.0 WITH LLVM-exception) | Complete compiler-builtins/LICENSE.txt plus matching MIT, Apache and LLVM-exception texts |
| GCC C++ headers and compiler-selected startup/runtime inputs | GPL-3.0-or-later WITH GCC-exception-3.1 | System license references, with the runtime exception preserved; shared implementations remain external |
| glibc headers and startup inputs | LGPL-2.1-or-later, with individual notices and exceptions | Separate system boundary; no libc implementation source or shared library is bundled |

[core_sysroot.py](../core_sysroot.py) rebuilds `core` and pure-Rust
`compiler_builtins` from matching installed Rust sources. The pinned
`compiler_builtins` manifest is 0.1.160. The Rust library copyright
inventory records core's separate Unicode data exception. Its retained
text also describes std and target components outside the allocator build.
[Third-party catalog](../third_party.md)

## Installed inventory

Look for `installed-notices.json` in `/usr/share/licenses/irralloc` or the
distribution's chosen destination. The inventory records component versions,
manifest hashes, declared and selected licenses and file hashes for the
installed notices. `packaging/rust-notices` retains the matching official
Rust texts with compiler provenance and hashes. Packaging rejects
mismatched notice provenance and changes to applicable declarations for
review. It uses local texts.

[Installer](../packaging/install_licenses.py) · [Rust notice provenance](../packaging/rust-notices/PROVENANCE.json)

## Separately supplied runtimes and tools

| Component | Source/provider terms to retain if distributed | Current relationship |
| --- | --- | --- |
| glibc runtime | LGPL-2.1-or-later, with individual source notices and exceptions | Shared runtime dependency; not bundled |
| libstdc++, its ABI support and libgcc | GPL-3.0-or-later WITH GCC-exception-3.1, with provider notices | Default C++ and unwinding runtime dependencies; not bundled |
| LLVM libc++ and libc++abi | Apache-2.0 WITH LLVM-exception and retained individual upstream notices | Optional C++ runtime selection; outside the default package profile |
| Unwinding provider | LLVM libunwind uses Apache-2.0 WITH LLVM-exception; Arch's standalone libunwind package declares MIT | The resolved provider determines the applicable component notices. |

`system-reference/` contains system-license texts for header/startup
inputs and linked libraries. The runtime binaries come from their
providers. Inspect ELF `DT_NEEDED` entries, loader resolution and selected
link inputs to identify those providers for a build. Separately installed
verification and packaging tools have their own terms.
[Tool and runtime catalog](../third_party.md)

## Complete source and evidence

The full vendor trees and selected SipHash snapshot preserve source-specific
notices even when the corresponding implementations are outside the link
graph. The vendored Cloudflare security-audit skill is MIT-licensed source
review tooling. Exported Miri documentation retains adjacent MIT and
Apache-2.0 license texts with MIT selected. Downloaded kernel/libc reference
trees and installed compiler distributions are outside the allocator
source and default package.

A runtime bundle, compiler image or additional source distribution has a
different input inventory. [License selection policy](LICENSING.md)
