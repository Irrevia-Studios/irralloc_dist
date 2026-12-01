# irralloc

irralloc replaces the C and C++ allocator on x86-64 Linux and provides a Rust
global-allocator adapter. Its Rust core manages allocation ownership, size
classes, reuse delays, guard pages and overwrite-detection canaries. Typed calls
also record a 32-byte type identity and an allocation-interface version. Small
allocations with different type/version records occupy permanently distinct
slabs, which are regions divided into equal-sized slots.

Optional counted references retain an allocation's storage after its owner
releases or moves it. Applications can select stricter type checking for free,
resize and reference operations. These checks operate at allocator boundaries;
application code remains responsible for pointer validity, object lifetime and
concurrent payload access.
Compiler clients can register [type-wide access assurances](docs/TRUSTED_ACCESS.md)
as queryable claims. Lifetime claims select uncounted ownership, and coverage
requires known typed operations. Complete claims select direct canary sampling;
lifetime plus coverage selects reuse zero-scan sampling. Zeroing and other
protection contracts remain active.

## Build, configure and use

The supported target is 64-bit x86-64 Linux with 4096-byte pages. Builds require
Clang/LLVM 23.1.6, Rust/Cargo 1.100.1, matching Clippy, Rustfmt and rust-src,
Python 3.11 or later, and the native development libraries listed in
[Build](docs/BUILD.md). Cargo uses the local vendored dependencies offline.

From the repository root:

```sh
BUILD_DIR=build-production python3 build.py
LD_PRELOAD="$PWD/build-production/libirralloc.so" ./application
```

The driver builds `libirralloc.so`, a shared library combining the Rust core and
C/C++ adapters through link-time optimization (LTO). Load it at program startup
or link it into the program. Rust applications select
`irralloc_allocator::Irralloc` as their global allocator and link the same library;
[Rust integration](docs/RUST.md) gives the manifest and loading steps.

Configuration is fixed when the library is built. For example, this selects the
compiler's baseline CPU and four arenas, the independently locked allocation
regions assigned to threads:

```sh
CONFIG_NATIVE=false CONFIG_N_ARENA=4 BUILD_DIR=build-portable python3 build.py
```

The default targets the build CPU. [Configuration](docs/CONFIGURATION.md) lists
the geometry, canary, quarantine, sampling and protection options. Quarantine
delays reuse by a bounded number of allocator operations. Runtime type and
reference policies are described in [API contracts](docs/CONTRACT.md),
[reference lifetimes](docs/REFERENCE_COUNTS.md) and
[process policy](docs/RUNTIME_POLICY.md).

## Operating limits

Use one allocator configuration per address space and return allocations to
their owner. The library requires startup loading; late `dlopen` is unsupported.
The glibc integration requires glibc 2.36 or later and a loader supporting packed
relative relocations. Ordinary Linux deployment requires non-executable sealed
memory-file support. The [gVisor compatibility mode](docs/GVISOR.md) permits
specific alternatives with a narrower policy-isolation contract.

Default slab regions reserve 12.25 TiB of virtual address space across four
arenas. Physical pages are committed on demand, and each live type/arena/class
combination can add fragmentation. One tebibyte (TiB) is 2^40 bytes.
Geometry, metadata and guard reservations
must fit the 128 TiB build-time budget; valid individual settings can exceed it
in combination. References can retain memory indefinitely. Quarantine and
sampling have finite capacity, and same-type stale pointers can remain usable
after address reuse. Memory protection keys are opportunistic by default;
hardware enforcement depends on the CPU, kernel and deployment.

| Task | Reference |
| --- | --- |
| Build, load or package the library | [Build](docs/BUILD.md), [package dependencies](docs/PACKAGE_DEPENDENCIES.md) |
| Understand allocation and synchronization | [Architecture](docs/ARCHITECTURE.md) |
| Evaluate protection boundaries and caller obligations | [Hardening](docs/HARDENING.md), [isolation](docs/ISOLATION.md), [unsafe boundaries](docs/UNSAFE.md) |
| Run checks and interpret results | [Verification](docs/VERIFICATION.md), [Kani and Loom](docs/VERIFICATION.md#rust-verification-with-kani-and-loom), [CI](docs/CI.md), [Miri](docs/MIRI.md) |
| Measure a workload | [Benchmarking](docs/BENCHMARKS.md) |
| Inspect dependency pins and source changes | [Dependencies](docs/DEPENDENCIES.md) |

## Integration scope

irralloc was forked from the GlassROM fork of hardened_malloc. That older
fork and current upstream hardened_malloc may have diverged, so current
upstream behavior and changes do not necessarily apply to irralloc.
irralloc has its own allocator and typed API contracts.

Browser and PartitionAlloc integrations have not been validated;
applications need allocation-contract and dependency review before adoption.

API and ABI stability are guaranteed only for the supported standard-library
allocation interfaces. Other interfaces may change between versions. Multiple
allocators in the same address space are unsupported, including mixed irralloc
versions or differently configured builds. Separate programs can link different
variants.

LD_PRELOAD and /etc/ld.so.preload deployment are supported. The recommended
approach is to compile variants with the required build flags, install them in
/usr/lib or beside each program, and select the variant at build-link time.
Programs with incompatible allocation contracts can keep their existing allocator.

Administrators can restrict reads of /etc/ld.so.preload using root:root ownership
with 0400, 0600 or 0700 permissions, ACLs, or SELinux/AppArmor policy. Ownership
alone does not deny reads; loader behavior, privilege and policy need deployment
validation. This is supported as administrator-controlled deployment, but is
not recommended as the primary selection mechanism. This repository's tests do
not establish selective loader behavior for every permission/LSM combination.

Optional cooperative compiler-managed reference counting collects the final
owning reference. It does not provide cycle collection or a compiler plugin.

x86 CHKTAG support is under development. It is absent from the current supported
implementation. Other architectures, including 32-bit x86 and ARM64 with MTE or
EMTE, remain outside scope unless the project adopts a permanent move away from
x86-64.

## Releases and development history

Public releases are source snapshots.
[Distribution repository](https://github.com/Irrevia-Studios/irralloc_dist)

Irrevia Studios manages access to the development commit history. Requests
are closed. The studio plans to open requests in the future.
[Contact Irrevia Studios](https://github.com/Irrevia-Studios)

## License and reporting

Project source uses the [MIT license](LICENSE). Vendored components retain their
[licenses and notices](third_party.md). Vulnerability reports follow the
[private reporting policy](security.md).

irralloc is independent of GrapheneOS™ and is neither affiliated with nor endorsed
by it. The retained GrapheneOS™ copyright notice attributes source work inherited
through the GlassROM fork. Trademarks belong to their respective owners. See
[trademarks.md](trademarks.md) for the Google names and gVisor runtime references
used in this repository.
