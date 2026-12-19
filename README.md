# irralloc

irralloc is a startup-loaded allocator for x86-64 Linux. It replaces the
standard C and C++ allocation interfaces, with optional typed calls and a Rust
global-allocator adapter. A single shared library, `libirralloc.so`, contains
the Rust core and the native adapters.

Small allocations use slabs, which divide pages into equal-sized slots.
Each slab stays assigned to one type and allocation-interface version for the
life of the process. The typed API can retain storage through counted references
after an owner releases or moves it. Guard pages, delayed reuse and canaries
limit or detect specific classes of memory errors at allocator boundaries.
Application code controls pointer validity, object lifetime and payload
synchronization.

## Build and load

Use Clang/LLVM 23.1.8, Rust/Cargo 1.100.1 with matching Clippy, Rustfmt and
rust-src, and Python 3.11 or later. The target requires 4096-byte pages.
The build uses the frozen local Cargo graph and combines the Rust and native
inputs through full link-time optimization. See [build prerequisites](docs/BUILD.md#prerequisites).

From the root of the source tree:

```sh
BUILD_DIR=build-production python3 build.py
LD_PRELOAD="$PWD/build-production/libirralloc.so" ./application
```

Link the library at build time to select it per program. Rust applications
declare `irralloc_allocator::Irralloc` as the global allocator and link the
same library. System preload through `/etc/ld.so.preload` is also supported.
Startup loading is required. Use one allocator configuration per address space
and return allocations to their owner. [Rust integration](docs/RUST.md)

## Select a deployment profile

| Decision | Current behavior |
| --- | --- |
| Run on machines other than the build host | The default targets the build CPU. Build with `CONFIG_NATIVE=false` to use the compiler baseline. |
| Set the arena count | Four arenas are enabled by default. The shared slab reservation is 12.25 TiB of virtual address space, with physical pages committed on demand. Each live type/arena/class combination can add fragmentation. |
| Require metadata protection keys | Memory protection keys (MPK) are opportunistic by default. Enforced mode needs compatible hardware and kernel support. |
| Deploy with glibc or gVisor™ | The glibc integration requires glibc 2.36 or later and loader support for packed relative relocations. Ordinary Linux needs non-executable sealed policy files. The detected gVisor mode has a narrower policy-isolation contract. |
| Integrate a compiler | Typed calls can enforce stricter free, resize and reference operations. Compiler clients can register type-wide access claims. Counted ownership collects the last reference. Cycle collection and a compiler plugin are outside the implementation. |
| Rely on interface stability | The supported standard-library allocator interfaces carry the API and ABI stability guarantee. Other interfaces can change between versions. |

[Configuration](docs/CONFIGURATION.md) · [gVisor compatibility](docs/GVISOR.md) ·
[Process policy](docs/RUNTIME_POLICY.md) · [Compiler access assurances](docs/TRUSTED_ACCESS.md)

Storage held by outstanding references can remain allocated indefinitely.
Quarantine and sampling have finite capacity. A stale pointer can still reach
a new allocation after same-type address reuse. Browser and PartitionAlloc
integrations remain unvalidated. Support is limited to x86-64 Linux, and x86
CHKTAG is outside the current implementation.

## Evaluate a build

| Question | Where to verify it |
| --- | --- |
| What must each caller provide? | [Allocation interfaces](docs/CONTRACT.md), [reference lifetimes](docs/REFERENCE_COUNTS.md), [unsafe boundaries](docs/UNSAFE.md) |
| Where do allocations go, and when are they reclaimed? | [Allocation paths](docs/ARCHITECTURE.md), [private regions and samples](docs/ISOLATION.md), [canaries](docs/CANARIES.md) |
| Which protections need compiler or platform support? | [Hardening](docs/HARDENING.md), [Linux interfaces](docs/KERNEL_API.md), [full LTO](docs/FULL_LTO.md) |
| What has a result actually exercised? | [Verification](docs/VERIFICATION.md), [Miri](docs/MIRI.md), [CI](docs/CI.md), [benchmarking](docs/BENCHMARKS.md) |
| Which inputs and notices go into a package? | [Dependencies](docs/DEPENDENCIES.md), [package requirements](docs/PACKAGE_DEPENDENCIES.md), [distribution licenses](docs/DISTRIBUTION_LICENSES.md) |

## Cite irralloc

On GitHub, open **Cite this repository** to copy the preferred citation in
APA or BibTeX. When citing a particular release, use its source snapshot's
citation metadata for the version and distribution URL.

The citation message describes the lineage. Include the lineage in your work
or publication when you cite irralloc. The references identify both upstream
repositories. [Citation metadata](CITATION.cff)

## Source and reporting

Stable releases are source snapshots. Irrevia Studios manages access to private
development history, and access requests are currently closed.
[Distribution repository](https://github.com/Irrevia-Studios/irralloc_dist)

Project source is available under the [MIT license](LICENSE). The
[third-party notices](third_party.md) identify retained terms and attribution.
Send vulnerability reports through the [private reporting process](security.md).
For conduct expectations and reporting, see the [Code of Conduct](CODE_OF_CONDUCT.md).
For decision, validation, and release rules, see [Governance](GOVERNANCE.md).

irralloc is independent of GrapheneOS™ and is neither affiliated with nor
endorsed by it. irralloc was forked from the GlassROM fork of hardened_malloc.
The retained GrapheneOS™ copyright notice attributes inherited source. Current
upstream behavior may differ. See the [trademark notice](trademarks.md).
