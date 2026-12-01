# Building and loading irralloc

irralloc builds as a dynamically linked shared object (DSO). Its Rust core and
C/C++ application binary interface (ABI) adapters are optimized together through
full link-time optimization (LTO). Intermediate representation (IR) is the
compiler form used to combine those inputs before machine-code generation.
The target uses the Executable and Linkable Format (ELF) and LP64, the data
model with 64-bit `long` and pointers and 32-bit `int`. Control-flow integrity
(CFI) checks selected indirect calls; Control-flow Enforcement Technology (CET)
adds hardware-supported control-flow mechanisms. Position-independent code
(PIC) supports shared-library loading, and a position-independent executable
(PIE) permits relocation of a program. Memory protection keys (MPK) restrict
metadata access on supporting systems. The undefined-behavior (UB) test profile
enables additional Rust precondition and debug checks.

The source tree includes an [Arch Linux PKGBUILD](ARCH_PACKAGE.md), a
[Gentoo live ebuild](GENTOO_PACKAGE.md), and
[Fedora and Debian/Ubuntu recipes](DISTRO_PACKAGES.md). The
[package dependency inventory](PACKAGE_DEPENDENCIES.md) lists compiler providers,
build tools, standard build environments and check dependencies.

`build.py` produces `libirralloc.so` from the Rust core and native C/C++ adapters
in one combined full-LTO Clang/LLD link. Rust emits deferred linker-plugin
bitcode; `full_lto.py` recombines its split units and writes regular full-LTO
archive members before linking them with the native full-LTO inputs. A standalone Cargo build does not produce the
supported shared-library configuration.

## Prerequisites

| Component | Required selection |
| --- | --- |
| Native compiler and linker | Clang/LLVM 23.1.6, Clang++, LLD |
| Rust tools | Rust/Cargo 1.100.1 with matching Clippy and Rustfmt components |
| Rust sources | Matching rust-src, including core's stdarch/portable-SIMD sources and compiler-builtins |
| Verification tools | Python 3.11 or later, clang-format, llvm-objdump, llvm-readelf, llvm-nm, llvm-ar, llvm-strip, opt, llvm-link, llvm-dis, llvm-as, llvm-modextract, llvm-bcanalyzer, llvm-cat; GCC for the external-consumer fixture |
| Independent development oracle | libsodium shared library for the SipHash comparison |
| Target | x86-64 Linux ELF LP64, 4096-byte runtime pages |
| Shared-policy kernel support | MFD_NOEXEC_SEAL, F_SEAL_EXEC and F_SEAL_FUTURE_WRITE; Linux 6.3 or suitable backports |

## Tool selection and relocation

`toolchain.py` selects absolute tool paths, checks versions and records them in
`toolchain.json`. Rust's embedded LLVM and the final native LLVM are separate
fields. Owned Clang inputs use the LLVM triple from the selected Rust target
specification, including a distribution's `x86_64-pc-linux-gnu` spelling. The
Rust/Cargo target remains `x86_64-unknown-linux-gnu`. Native and Rust host links use Clang and the selected
LLD. The external GCC consumer fixture retains GCC and its system linker.

Rust target crates, the rebuilt sysroot and host tools explicitly use
`-C relocation-model=pic -C force-frame-pointers=no`. The latter permits frame
pointer omission; it does not prohibit frames required by individual functions.
Native C/C++ compilation uses `-fomit-frame-pointer`. These options do not
rebuild the installed standard library used by host tools.

Polly discovery checks frontend and linker support independently. When the
selected tools need a plugin, native compilation loads `LLVMPolly.so`; LLD
loads it for option registration and pipeline registration. Discovery checks
`lib` and `lib64` below each tool's prefix. An enabled build without Polly
support fails. Plugin paths and hashes are recorded.

Distro Rustfmt or Clippy builds that omit the Rust commit from their version
output must match the compiler's distro source package. Select a clean Cargo
home as well as the intended `PATH`: Cargo can otherwise find Rustup subcommand
shims from another toolchain before the selected formatter or Clippy driver.

Shared native inputs use `-fPIC`; the allocator's final Clang link explicitly
uses `-shared -fPIC`. Common native fixture executables and the Rust CFI client
use `-fPIE -pie` at compile/link time. The futex shim linked into Rust's PIE host
fixture uses `-fPIC`. The CFI client's PIE addresses identify DSO callbacks;
non-PIE executable PLT stubs fall outside that DSO's closed-world CFI target set.

Use `IRRALLOC_CXX_STDLIB=libc++` to select libc++; the default is libstdc++.
The compiler locates libc++abi. A nonstandard runtime directory gets a
transitive RPATH for sibling libc++abi/libunwind dependencies; standard
`/usr/lib` and `/usr/lib64` paths need no added RPATH. Deploy the selected
libraries at those recorded paths or configure the target loader accordingly.
Packed relative relocations require loader support, including glibc 2.36 or
later for the glibc integration.

The detected [gVisor path](GVISOR.md) requires the official proc marker and has
narrower policy-isolation guarantees. It cannot satisfy enforced MPK when the
interface is unavailable.

## Production

From the repository root, with unrelated `CONFIG_*` and Rust flag variables
unset:

```sh
export CARGO_NET_OFFLINE=true
BUILD_DIR=build-production python3 build.py
python3 verify.py --build-dir build-production
```

Production disables Rust UB checks and debug assertions. Overflow checks,
allocator invariants, combined LTO, CFI/CET instrumentation and native sanitizer
traps remain enabled. Rust panics abort. `-Z location-detail=none` omits file,
line and column details from Rust callers and panics, including in the rebuilt
core and dependencies.
The release profile explicitly disables debug information, split debug output
and incremental compilation; it keeps `strip = "debuginfo"` and overflow checks.
The combined-LTO driver also disables incremental compilation and supplies
`debuginfo=0`, `split-debuginfo=off` and `strip=debuginfo` to direct rustc builds
of the core and host tools. UB test builds still explicitly enable their debug
assertions and unsafe-precondition checks; the Miri profile is unchanged.
C++ headers receive `_GLIBCXX_ASSERTIONS` and libc++
FAST hardening. Both settings are supplied on every C++ compile. The selected standard library
consumes its own setting.
ABI-changing `_GLIBCXX_DEBUG` containers are excluded.

Owned-code Clippy checks use the matching Rust compiler and deny all five
groups (`all`, `pedantic`, `nursery`, `cargo`, `restriction`), with `--no-deps`
and `-D warnings`. Source-local exceptions retain their stated reasons.
Cargo separately reports an unused `chacha20poly1305` manifest dependency in
the default SipHash build: that dependency is used by the selectable ChaCha
canary backend. It remains in the frozen graph for that build-time selection;
the expected manifest warning is not a Clippy failure and is not globally
suppressed. Native production inputs retain `-Weverything -Werror`.

For application translation units, use both settings too:

```sh
-D_GLIBCXX_ASSERTIONS -D_LIBCPP_HARDENING_MODE=_LIBCPP_HARDENING_MODE_FAST
```

Use `_LIBCPP_HARDENING_MODE_DEBUG` instead of FAST in debug/test compilation.
Loading irralloc cannot enable assertions in already compiled application or
standard-library code.

The [full-LTO pipeline](FULL_LTO.md) retains per-member conversion records,
checks type attachments and protection flags, and inspects the merged final IR.
LLD temporary bitcode is retained in the build directory; `full-lto.json`
identifies the regular LTO module and the pre-strip linked binary.

The driver rebuilds `core` and pure-Rust `compiler_builtins` locally because Rust
CFI requires a matching instrumented sysroot. Experimental compiler switches
use `RUSTC_BOOTSTRAP=1`. No registry or toolchain downloads occur during builds.
Root and primitive lockfiles use only the active local crates described in
[DEPENDENCIES.md](DEPENDENCIES.md).

`BUILD_DIR` selects an output directory. The driver records configuration,
compiler commands, Rust invocations and hardening flags beside the library. Its
completion marker is written only after successful linking, full-LTO inspection
and production stripping.

Build and full-LTO commands have a 1,800-second deadline each. Set
`IRRALLOC_BUILD_TIMEOUT` to a positive finite number of seconds for slower
builders. A timeout leaves no successful build marker and records the command,
deadline and decoded partial output. Native fixture deadlines remain separate.
Tool validation is cached only inside the validating Python process; an
inherited `IRRALLOC_TOOLS_READY` value cannot skip compiler/version selection.
The tracked Rust compiler wrapper must retain its executable archive mode;
build configuration does not change source permissions.

Production `libirralloc.so` has all private symbols stripped. Its unstripped
`libirralloc.test.so` companion supplies private offsets to protection fixtures;
verification compares every allocated ELF section against the production file.
UB test libraries and fixture executables retain their symbol tables. Verification reads
that profile and discards unrelated inherited `CONFIG_*` options before rebuilds.

Polly runs in native compilation and the combined-LTO link with DCE, inlining,
context-aware AST generation, strip-mine vectorization and invariant-load hoisting.
`CONFIG_POLLY=false` disables it for measurement. `tests/optimization_probes.py`
checks actual native/LTO transformation and loop output before timing; allocator
measurements use `tests/benchmark.py`. Measure allocator workloads before
selecting a different optimization profile.

## Optimized UB checks

```sh
CONFIG_RUST_UB_CHECKS=true BUILD_DIR=build-ub python3 build.py
python3 verify.py --build-dir build-ub
```

This test build retains optimization level 3 and enables Rust unsafe-precondition,
strict-initialization and extra constant-evaluation checks, with debug assertions.
The rebuilt core and host fixtures use the same UB setting. C++ libc++ headers
select DEBUG hardening in this profile. Linking irralloc does not enable header
assertions in application code or precompiled standard-library routines.

## Startup integration

```sh
LD_PRELOAD="$PWD/build-production/libirralloc.so" ./application
```

/etc/ld.so.preload is also supported. Prefer separately configured variants
linked to the intended programs at build time, as described in the README.
Multiple allocators in one address space are unsupported.

Linking the library at startup is also supported. The DSO has `NOOPEN`; loading
it later with `dlopen` is unsupported. Allocations must return to their owning
allocator. Existing allocator-specific dependencies need application review.
Global C++ replacements are controlled by `CONFIG_CXX_ALLOCATOR`; typed C++ hooks
remain available when it is false. Cross-DSO CFI is unsupported.

The default `CONFIG_NATIVE=true` targets the build CPU in Rust and native code.
`CONFIG_NATIVE=false` uses the compiler baseline. Hardware CET and MPK enforcement
have additional platform requirements; compiler flags alone do not establish them.

Canaries default to SipHash-2-4. Select another backend at build time:

```sh
CONFIG_CANARY_BACKEND=chacha BUILD_DIR=build-chacha python3 build.py
CONFIG_CANARY_BACKEND=xor BUILD_DIR=build-xor python3 build.py
```

Both states keep their zero byte for every backend. XOR is an explicitly weaker
linear option; see [CANARIES.md](CANARIES.md). Direct Cargo builds and the primitive
fixtures use the same option and default.

Slab canary caching is enabled by default. `CONFIG_CANARY_CACHE=false` disables
it. Cache memory and isolation-budget costs are recorded in [CANARIES.md](CANARIES.md).

## Compiler counter inspection

Use a separate diagnostic build with the release hardening retained:

```sh
CARGO_NET_OFFLINE=true CONFIG_NATIVE=false \
IRRALLOC_LAYOUT_SEED=7728973514681167833 \
IRRALLOC_PROFILE_DIR="$PWD/builds/profile/raw" \
BUILD_DIR=builds/profile python3 build.py
python3 tests/profile_counts.py --build-dir builds/profile --output builds/profile-counts
```

The output directory for collected counts must be new. Each workload has its own
raw and merged profile. The runner checks the malloc provider and records source,
DSO and fixture hashes, actual configuration and hardening. Build-time source
hashes are in `build-source.json`; Git observations can be absent for archives.

Rust uses `-C profile-generate` without injecting profiler_builtins into the
rebuilt no_std sysroot. The final Clang link supplies one profiling runtime.
Value profiling is disabled to avoid allocation callbacks inside the allocator;
counter updates are atomic. LTO preoptimization modules are retained, and the
collector maps raw counter indices to their IR update sites. Inlined update
sites can share a counter; do not add their repeated annotations together.
Some counters count loop iterations rather than function entries.

Use the matching DSO/profile/IR together. Counts describe the recorded workloads,
including process startup; an unobserved branch remains unproven. Instrumented
timings include counter overhead. The profile is for inspection; the release
path does not consume those counters as optimization feedback.

## Development checks

[KERNEL_API.md](KERNEL_API.md) describes the Linux boundary and the focused
check against headers exported from one verified kernel source release.

For allocation-reuse costs and simulated compiler access assurances, compare
completed production builds made on the same host with the same toolchain and
`IRRALLOC_LAYOUT_SEED`. Their allocator configuration must match, except that
`CONFIG_CANARY_CACHE` may differ to measure caching separately:

```sh
python3 tests/reuse_benchmark.py \
  --build baseline=/path/to/baseline-production \
  --build current=/path/to/current-production \
  --output builds/reuse-comparison --trials 7
```

The runner checks the actual allocator provider and records source/library
hashes, build flags, raw trials, medians, quartiles and ranges. It interleaves
builds and keeps API modes adjacent for each workload, reversing their order
on alternate trials. Defaults cover sizes 0, 16, 128, 500 and 4096, one/four
threads and batches of one/64. Each worker warms up 16384 allocation/free pairs
outside timing, then times 65536 pairs; `--operations` changes the latter count.
Payload access consists of volatile first/last-byte writes, with no dereference
for size zero. Registration and thread creation/teardown are outside timing.

Mode zero uses ordinary malloc/free. Mode one uses a known descriptor and typed
entry points without assurances. Mode two registers `TYPED_ALLOC_ACCESS_ALL`
before the descriptor's first allocation and consistently uses typed allocation
and free. Each size has a distinct full identity. All three explicitly select
manual process ownership; compiler-managed counted ownership is disabled and
lifetime-assured storage receives no reference-count calls. Comparing modes one
and two isolates the assurances from typed-entry costs. This explicitly
simulates compiler claims; ordinary safe Rust through GlobalAlloc does not
register them. Complete claims sample direct active-canary checks and lifetime
plus coverage samples WAF payload zero-scans at the configured lottery rate.
Zeroing, padding initialization, adjacent/inactive checks, quarantine, ownership,
type and metadata protections remain; the bounds claim can skip padding scans.
Use the default 1-in-10000 lotteries for the ordinary production comparison.
Shared-container timings have scheduling noise; small differences need stronger
evidence before being treated as performance changes.

```sh
cargo fmt --package irralloc
cargo fmt --manifest-path tests/primitives/Cargo.toml
rustfmt --edition 2024 tests/*.rs
clang-format -i native/*.c native/*.cpp include/*.h tests/*.c tests/*.cpp
cargo fmt --manifest-path rust/irralloc-allocator/Cargo.toml
cargo fmt --manifest-path tests/rust-wrapper/Cargo.toml
python3 tests/matrix.py --output builds/matrix
```

The root `.clang-format-ignore` excludes `vendor/**`. Formatting and source review
apply to owned code; complete upstream sibling trees retain their formatting.
Cargo manifests enable Clippy `all`, `pedantic`, `nursery`, `cargo` and
`restriction`. Verification uses `--no-deps -D warnings`; allowances require a
specific source-level reason. Native compilation uses `-Weverything` and default
`-Werror` with named language/ABI compatibility exclusions.

`tests/matrix.py` runs nineteen profiles: production, default UB, explicit cache,
cache with immediate reuse, no-cache, no-canary, ordinary adjacency disabled,
ChaCha/XOR canaries, forced sampling,
compact, random-layout, single-arena, tiny-metadata, enforced-MPK, tolerant,
warnings-fatal, zero-on-alloc and explicitly disabled gVisor compatibility. It also
runs the independent mixed-language LTO/CFI probes. `--profiles` selects a subset;
`--reuse-build` requires exact recorded options and assumes unchanged source;
`--skip-probes` omits those probes.
Results and logs are written under `--output`.
Every profile runs the bounded gVisor syscall shim; those fixtures distinguish
runtime detection, specific unsupported operations and enforced-MPK diagnostics.
With probes enabled, production and default-UB also run the Rust indirect-call
fixture described in [FULL_LTO.md](FULL_LTO.md). It builds a test-only allocator
DSO from the recorded link inputs, without changing production sources or exports.
It can be run independently:

```sh
python3 tests/rust_cfi_check.py --build-dir build-production
```

The completed `rust-cfi-results.json` contains pre-lowering IR, optimized IR,
dispatch assembly, source/binary hashes and positive/negative outcomes.
`tests/evidence_check.py --rust-cfi /path/to/rust-cfi-results.json` adds its
completion checks to a selected native matrix. Repeated `--rust-cfi` arguments
check additional reports, including rejection of an incomplete completion flag.
The focused driver writes progress separately and atomically publishes its
completed report after the final compiler checks. Exporters still require the
terminal check; process success alone is insufficient evidence.

The explicit cache profiles exercise ordinary quarantine and immediate reuse.
They disable sampling so adjacent-slot corruption and protected-neighbor tests
use deterministic slab geometry, across shared cached and private uncached paths.
The cache profile forces always checking with lottery rate zero; cache-reuse
uses lottery rate one. The adjacent-off profile disables ordinary checks while
requiring privileged checks. Default profiles retain the 1-in-10000 lottery.
A `no-cache` profile retains the uncached path. Private isolation domains and
slot sizes above 512 bytes bypass the cache; private-domain production budgets
remain unchanged. `tests/evidence_check.py` accepts a native matrix alone and
repeated `--profile` directories for separately completed profiles.

The [Kani and Loom procedures](VERIFICATION.md#rust-verification-with-kani-and-loom)
cover selected Rust bookkeeping properties and atomic schedules with standalone
offline checks.

The Miri bookkeeping profile is `tests/miri/Cargo.toml`'s `miri` profile.
It uses a pinned nightly without replacing the stable/native release tools:

```sh
python3 tests/miri_check.py --seeds 64
```

See [MIRI.md](MIRI.md) for maximum checking, offline sysroot setup, borrowed
bookkeeping coverage, logging and the modeled Linux boundaries. Interpreter
results complement, rather than replace, the native/UB profile matrix. The
current pin is nightly-2026-11-28; install its matching components as documented
there. The guide describes checking flags and modeled operating-system limits.

Focused checks accept a completed build:

```sh
python3 tests/review_check.py --build-dir build-ub
python3 tests/refcount_check.py --build-dir build-ub
```

The tiny pool uses `CONFIG_TYPE_METADATA_REGION_SIZE=4096` and zero slab random
and queue lengths. Its drivers are `tests/metadata_pool_check.py` and
`tests/refcount_check.py`; the ordinary full verifier is unsuitable for that pool.
