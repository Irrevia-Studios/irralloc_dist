# Build and load irralloc

Build `libirralloc.so` with the repository driver. It combines the Rust
allocator and native C/C++ adapters in one full link-time optimization (LTO)
link. Cargo alone produces a Rust archive for development. The supported
shared object also needs the native adapters, rebuilt sysroot and verified
link described here. [Full-LTO pipeline](FULL_LTO.md)

## Prerequisites

| Component | Required selection |
| --- | --- |
| Target | x86-64 Linux ELF LP64, 4096-byte pages |
| Compilers | Clang/Clang++ and LLVM/LLD 23.1.8, and Rust/Cargo 1.100.1 |
| Matching components | Clippy, Rustfmt, rust-src with core, stdarch, portable SIMD and compiler-builtins |
| Tools | Python 3.11+, clang-format, llvm-objdump, llvm-readelf, llvm-nm, llvm-ar, llvm-strip, opt, llvm-link, llvm-dis, llvm-as, llvm-modextract, llvm-bcanalyzer and llvm-cat |
| Consumers and independent checks | GCC 12+ for external fixtures, libsodium for the SipHash oracle, C++ headers and runtimes appropriate to the profile |
| Ordinary Linux shared policy | `MFD_NOEXEC_SEAL`, `F_SEAL_EXEC` and `F_SEAL_FUTURE_WRITE`, as in Linux 6.3 or with suitable backports |

Put the selected tools on PATH and clean unrelated `CONFIG_*` and Rust flag
overrides. A clean Cargo home helps avoid picking Rustup shims for Clippy
or Rustfmt from another install. A distro formatter that omits the compiler
commit in its version output needs the matching distro toolchain source.
The driver records tool paths, versions and compiler identities in
`toolchain.json`. Rust's embedded LLVM and the native LLVM are recorded
separately. [Tool selector](../toolchain.py)

For native packages, select the recipe and dependency set for
[Arch Linux](ARCH_PACKAGE.md), [Gentoo](GENTOO_PACKAGE.md), or
[Fedora, Debian and Ubuntu](DISTRO_PACKAGES.md).
[Package dependencies](PACKAGE_DEPENDENCIES.md)

## Build production and optimized UB profiles

Run from the checkout root:

```sh
export CARGO_NET_OFFLINE=true
BUILD_DIR=build-production python3 build.py
python3 verify.py --build-dir build-production
```

For optimized undefined-behavior (UB) checks, use a separate directory:

```sh
CONFIG_RUST_UB_CHECKS=true BUILD_DIR=build-ub python3 build.py
python3 verify.py --build-dir build-ub
```

| Setting | Production | Optimized UB |
| --- | --- | --- |
| Rust | Optimization level 3, overflow checks and aborting panics. Debug info, split debug output, debug assertions, UB, strict-init and extra const checks off. | Retains release optimization and enables Rust debug assertions, unsafe-precondition, strict-init and extra const checks. |
| Native | CFI, CET instrumentation, sanitizer traps and combined full LTO. | Retains the same compiler-boundary protections. |
| C++ | libstdc++ assertions and libc++ FAST flags supplied on every compile. | libstdc++ assertions and libc++ DEBUG. |
| Output | Stripped `libirralloc.so` with `libirralloc.test.so` for private fixture layouts. | Library and fixture symbol tables retained. |

Use the standard library's assertion option when compiling application
translation units. The allocator library cannot apply it to existing binaries.
For both supported C++ libraries, the production flag pair is
`-D_GLIBCXX_ASSERTIONS -D_LIBCPP_HARDENING_MODE=_LIBCPP_HARDENING_MODE_FAST`.
Use `_LIBCPP_HARDENING_MODE_DEBUG` for libc++ checks in debug/test code.
ABI-changing `_GLIBCXX_DEBUG` containers are excluded.

## Tool selection and linking

Native IR uses the selected Rust target's LLVM triple, including a
distribution's `x86_64-pc-linux-gnu` spelling where applicable. Cargo's
target remains `x86_64-unknown-linux-gnu`. Native and Rust host links use
Clang and LLD; independent GCC consumers use their system linker. Shared
inputs use PIC. Fixture executable inputs use PIE where selected, including
the Rust CFI client. Rust target/sysroot and host tools request PIC and
permit frame-pointer omission. Native code uses `-fomit-frame-pointer`.
The installed host standard library is unchanged.

The driver rebuilds `core` and pure-Rust `compiler_builtins` from matching
rust-src so Rust CFI reaches the combined link. Experimental compiler
switches use `RUSTC_BOOTSTRAP=1`. Build resolution is offline from the
[frozen local graph](DEPENDENCIES.md). In the default SipHash profile Cargo
may report the manifest's ChaCha canary dependency unused. The selectable
backend keeps that dependency in the graph. Owned Clippy remains
`--no-deps -D warnings`.

Polly is selected for native compilation and LLD separately. Discovery looks
for built-in support or a plugin in the selected prefixes' `lib` and `lib64`.
The driver records plugin paths and hashes and rejects an enabled profile
without support. `CONFIG_POLLY=false` gives a comparison profile.
`tests/optimization_probes.py` checks native and link-time transformations.
Use application workloads for allocator performance comparisons.
[Benchmark cases](BENCHMARKS.md)

The optional bounds-safety probe is per language. It records accepted
`-fbounds-safety` or experimental frontend flags in `native-policy.json`.
Dependent C++ annotations preserve deduction where the frontend only
supports annotations. `CONFIG_BOUNDS_SAFETY=false` bypasses the optional
probe and leaves native bounds sanitization active.

## Startup integration

```sh
LD_PRELOAD="$PWD/build-production/libirralloc.so" ./application
```

Link at startup to opt in per program, or select the allocator with the
loader's preload mechanism. The DSO uses NOOPEN. Late `dlopen` is unsupported.
Use one allocator per address space and return storage to its owner.
`CONFIG_CXX_ALLOCATOR=false` removes global C++ replacements while retaining
typed hooks. [Allocation interfaces](CONTRACT.md)

The default `CONFIG_NATIVE=true` targets the build CPU. False selects the
compiler baseline. Use glibc 2.36 or later and a loader that supports packed
relative relocations. The default C++ library is libstdc++. Set
`IRRALLOC_CXX_STDLIB=libc++` to select libc++. The driver locates libc++abi.
A nonstandard runtime directory gets a transitive RPATH for its sibling ABI
and unwinding libraries. Check the deployment loader path against the
recorded build. [Linux compatibility path](GVISOR.md) ·
[Rust GlobalAlloc](RUST.md)

## Check build completion

Inspect the requested `BUILD_DIR`. `build-complete.json` follows successful
linking and inspections and records digests for the public library, build
configuration, header and source record. Verification checks the library
and configuration against this marker. Packaging also checks the header
before staging it. The native matrix and evidence export compare the source
record with the current build files and vendored dependencies. The build
also records flags, compiler invocations, converted bitcode and final IR.
Production verification compares allocated ELF sections in the test
companion with the stripped library. Rebuilds for verification restore the
recorded configuration.

Build and full-LTO subprocesses have a 1800-second default deadline.
Set `IRRALLOC_BUILD_TIMEOUT` to a positive finite number of seconds to
adjust it. A timeout records the command and any decoded partial output.
The build marker indicates current completion. Native fixtures have
separate deadlines. Tool validation only caches within the running
Python process. The tracked compiler wrapper must remain executable.
[Evidence checks](VERIFICATION.md#read-a-completed-report)

## Compiler counter inspection

Use a distinct diagnostic build:

```sh
CARGO_NET_OFFLINE=true CONFIG_NATIVE=false \
IRRALLOC_LAYOUT_SEED=7728973514681167833 \
IRRALLOC_PROFILE_DIR="$PWD/builds/profile/raw" \
BUILD_DIR=builds/profile python3 build.py
python3 tests/profile_counts.py --build-dir builds/profile --output builds/profile-counts
```

Use a fresh output directory. Each workload records its raw and merged counter
profile, actual provider and DSO, source and fixture hashes. The final link
supplies one profiling runtime. Counter updates are atomic and value profiling
is disabled. The collector maps raw indices to preoptimization IR update
sites. Inlined sites can share counters and some count loop iterations.
Interpret the counts with the matching library and IR. They describe executed
events including startup, with measurement overhead. Production does not
consume them as optimization feedback.

## Development checks

```sh
cargo fmt --package irralloc
cargo fmt --manifest-path tests/primitives/Cargo.toml
cargo fmt --manifest-path rust/irralloc-allocator/Cargo.toml
cargo fmt --manifest-path tests/rust-wrapper/Cargo.toml
rustfmt --edition 2024 tests/*.rs
clang-format -i native/*.c native/*.cpp include/*.h tests/*.c tests/*.cpp
python3 tests/matrix.py --output builds/matrix
```

Format owned code and keep vendor trees outside broad formatting. All five
owned Clippy groups deny diagnostics, with scoped, reasoned exceptions.
Native compiles retain `-Weverything` and default `-Werror` with named
compatibility exceptions. The standalone header fixtures test the current
C and C++ dialect sets under both Clang and GCC.
[Development driver](../tests/development_check.py) · [Owned lint driver](../tests/lint_check.py)

The native matrix covers nineteen profiles and independent LTO/CFI and
optimization controls. Use `--profiles` for a subset, `--reuse-build` only
for exact recorded options and matching source, and `--skip-probes`
deliberately. Cache and adjacency profiles use predictable slab geometry
with sampling disabled. Each profile runs the bounded gVisor shim, including
the disabled and enforced-MPK branches. Enforced MPK rejection on
unsupported hardware gives startup evidence. The tiny pool profile uses a
4 KiB metadata pool and zero slot quarantine multipliers, with dedicated
metadata and reference drivers. [Matrix definitions](../tests/matrix.py)

Select the separate [kernel-header check](KERNEL_API.md), [Miri interpreter](MIRI.md),
[Kani and Loom checks](VERIFICATION.md#rust-verification-with-kani-and-loom)
or focused native drivers based on the code path. The
[verification guide](VERIFICATION.md) lists the evidence each result covers.
