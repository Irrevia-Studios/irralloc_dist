# Testing irralloc

irralloc combines Rust allocation bookkeeping, native C/C++ interfaces and Linux
mapping operations. Its tests cover those boundaries with compiled fixtures and
an interpreted Rust bookkeeping model. Each result applies to the source,
configuration, tools and execution environment recorded for that run.

## CI workflows

Each repository's Actions tab shows the four workflows for its `master` pushes.

| Workflow | What it exercises |
| --- | --- |
| Native test suite | The nineteen-profile allocation matrix, both supported C++ standard libraries, builds without global C++ replacements, and compiler/linker controls. |
| Distribution CI | Production and optimized undefined-behavior (UB) profiles, package recipes, notice staging, installation and consumer smoke tests on Arch Linux, Fedora, Debian and Ubuntu. |
| Clippy and formatting | All five owned-code Clippy lint groups, the three canary backends, the Rust adapter, Rustfmt and clang-format. |
| Miri bookkeeping checks | Actual Rust bookkeeping modules with modeled operating-system boundaries, using Stacked Borrows and Tree Borrows with 64 scheduling seeds each. |

[CI.md](CI.md) explains workflow security and package publication. Publication
requires the distribution jobs; the native and Miri results remain relevant
when deciding whether a revision is suitable for deployment.

## Running selected checks locally

[BUILD.md](BUILD.md) lists the required tools and production/test configurations.
Complete a build before running a driver against it:

```sh
BUILD_DIR=build-production python3 build.py
python3 verify.py --build-dir build-production
```

For a change to ownership, references or the Rust adapter, select the relevant
driver against that completed build:

```sh
python3 tests/review_check.py --build-dir build-production
python3 tests/refcount_check.py --build-dir build-production
python3 tests/wrapper_check.py --build-dir build-production
```

The optimized UB profile uses `CONFIG_RUST_UB_CHECKS=true`. It retains release
optimization and enables Rust precondition/debug checks. The full package driver
is `packaging/check.py`; the native matrix driver is `tests/matrix.py`.
Tiny-metadata and unsupported enforced-protection configurations have dedicated
drivers and rejection expectations described in the build guide.

`tests/lint_check.py --output builds/lint` runs owned-library Clippy and format
checks. The Rust files under `tests/` use custom drivers, so Cargo's default
integration-test harness is unsuitable for the allocator root.

## Rust verification with Kani and Loom

Heavy Kani tests stay out of CI, default commands and routine validation.
Before running a heavy harness, warn the user about expected RAM, temporary
disk use and runtime and obtain explicit approval for that harness. Agents
implementing heavy harnesses update the applicable agent instructions and
this guide when implementation is complete.

Run these checks from the repository root. The [Kani toolchain pin](../tests/kani/toolchain.json)
records the official x86-64 Linux release, archive checksum, compiler nightly,
and bundled CBMC version. Verify the archive against the pin and the matching
Rust components against the signed release manifest before extracting them.
Put the installed `kani` on `PATH` and confirm `kani --version`. Use the
release compiler for native builds and the Loom tests.

For a manually unpacked Kani release, set `KANI_RELEASE` to the release
directory and `KANI_RUST` to the matching Rust installation. Define the command
in the shell that will run the proofs.

```sh
kani() {
  PATH="$KANI_RUST/bin:$KANI_RELEASE/bin:$PATH" \
    LD_LIBRARY_PATH="$KANI_RUST/lib:$KANI_RUST/lib/rustlib/x86_64-unknown-linux-gnu/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
    "$KANI_RELEASE/bin/kani-driver" "$@"
}
kani --version
```

Kani checks the production Rust functions named below under the harness input
assumptions. Run the extended and compact small-size configurations and both
large-size rounding modes.

| Harness | Checked property |
| --- | --- |
| `slot_bitmap` | First free slot in circular order and exact rank selection for every free slot in a 1–256-slot bitmap. An exhausted rank returns no slot. |
| `reference_state` | Increment, decrement, owner retirement, destructive-clear marking and resize with reference changes for packed reference states. |
| `geometry` | Smallest fitting class, including alignment through one page, checked canary adjustment, alignment and page rounding, and large-size rounding. The copy guard accepts exactly representable, disjoint numeric ranges. The abort boundary is modeled. |
| `memory` | Zero scanning for subranges of a 64-byte buffer with at most one nonzero byte and for arbitrary contents of a 41-byte buffer. Exact free-list link round trips. |
| `canary_cache` | Active and inactive tag selection, identity isolation, and invalidation after bank replacement for a 256-slot class. Separate banks retain their entries in a 64-slot class. Tag derivation is modeled. |
| `canary` | Exact address, type and generation encoding, active and inactive key selection, and the reserved zero byte. The hash and two key draws are modeled. |
| `access_policy` | Check selection for every claim mask and either valid lottery outcome, plus permanent registration and first-use rules. The draw is modeled. |
| `runtime` | Write-once lifecycle and privilege choices, mutually exclusive modes, independent saturating byte counters and separate guard attempt and fallback counts. Restart advice covers the rounded class-pressure and material-waste thresholds, absolute retired-byte pressure, the retirement ratio, and the age, observation and latch rules. The clock is modeled. |
| `fork_state` | Bootstrap recovery on a change of process ID and one admitted resize drained across two shards before either fork completion path reopens admission. The process ID and futex operations are modeled. |
| `moving_resize` | Exactly one completion, unchanged old ownership and payload on allocation failure, and transfer only after copying the minimum extent on success. Allocation, each observed payload byte and the owning-lock completion are modeled. |
| `padding` | Only the owned padding is checked in an arbitrary eight-byte buffer, for every extent and capacity within it and either bounds-policy result. |
| `random` | No stream reads for bounds zero and one. The first draw is arbitrary, with one guaranteed fallback draw, for 32-bit sampling bounds 2–257 and the 64-bit bound 2³² + 1. A split-cache read preserves order, and the 257th refill begins a new stream at word zero. Entropy, stream generation and erasure are modeled. |
| `reciprocal` | Upstream division by 4096 for every 64-bit numerator. Non-power-of-two cases cover stride 48 at the first and last 4096 groups of complete 32-bit quotients and stride 49152 with 16-bit quotients and every valid remainder. |
| `bookkeeping` | One-slot slab allocation and exhaustion, all 49 slab metadata layouts at a 64 MiB class-region extent with and without nonces, sampled-page ownership and retirement in a two-slot pool, and large lookup through a tombstone in a four-entry table. |
| `type_registry` | An aligned range must fit within the published high-water mark. Exhaustion and failed page commitment preserve the previous extent. Fresh reference arrays are sized and indexed for 1–256 slots. Recycling two 256-slot arrays clears their links and leaves the 255-slot list separate. Repeated descriptors keep their first owned canonical text, and two entry versions get different slab bins. The model provides a two-page logical pool with backing storage for accesses within the first page. |

```sh
(
  set -e
  for proof in slot_bitmap reference_state memory canary_cache access_policy runtime fork_state padding; do
    RUSTFLAGS='--edition=2024' \
      kani --solver kissat --target-dir "builds/kani/$proof" "tests/kani/$proof.rs"
  done
  for geometry in extended compact_geometry page_sized_large; do
    flags='--edition=2024 --check-cfg=cfg(compact_geometry) --check-cfg=cfg(page_sized_large)'
    if [ "$geometry" != extended ]; then
      flags="$flags --cfg=$geometry"
    fi
    RUSTFLAGS="$flags" kani -Z stubbing --solver kissat \
      --target-dir "builds/kani/$geometry" tests/kani/geometry.rs
  done
  RUSTFLAGS='--edition=2015 --check-cfg=cfg(test)' \
    kani --solver kissat --target-dir builds/kani/reciprocal tests/kani/reciprocal.rs
  RUSTFLAGS='--edition=2024 --check-cfg=cfg(slab_canary_layout)' \
    kani --solver cadical --target-dir builds/kani/bookkeeping tests/kani/bookkeeping.rs
  RUSTFLAGS='--edition=2024 --check-cfg=cfg(slab_canary_layout) --cfg=slab_canary_layout' \
    kani --solver cadical --target-dir builds/kani/slab-canary-layout \
      tests/kani/bookkeeping.rs --harness slab_metadata
  RUSTFLAGS='--edition=2024' kani --solver cadical \
    --target-dir builds/kani/moving-resize tests/kani/moving_resize.rs
  RUSTFLAGS='--edition=2024' kani --solver cadical \
    --target-dir builds/kani/random tests/kani/random.rs
  RUSTFLAGS='--edition=2024 --cfg=canary_backend="siphash" --check-cfg=cfg(canary_backend,values("siphash","chacha","xor"))' \
    kani --solver cadical --target-dir builds/kani/canary tests/kani/canary.rs
  RUSTFLAGS='--edition=2024' kani -Z unstable-options --solver cadical \
    --target-dir builds/kani/type-registry tests/kani/type_registry.rs \
    --cbmc-args --unwindset memcmp.0:36
)
```

The `type_registry` command raises the modeled `memcmp` loop bound to cover
the full 32-byte digest while retaining the harness bounds for metadata traversal.

Loom explores schedules for the production claim-registration code using
instrumented atomics, including two different masks competing with first use.
The reference test uses a Loom mutex to serialize actual packed state changes
and checks for exactly one reclamation decision when an owner and two
reference holders release an allocation. It runs both reference models.
The production runtime selection code is checked for concurrent lifecycle
choices and concurrent privileged publication. Loom also exercises the
production futex gate, including its spin path. It tracks exclusive payload
access and preservation of updates during two contending handoffs with up to
two preemptions. The fork models use the same preemption bound. One checks the
production prepare and parent lock sequence against an owner, registry and pool
lock chain, with two private and two shared classes. The other checks two movers
on separate shards against a single fork prepare and reopen. It models
sequential consistency with a shared total order and checks the ordering chosen
at each atomic call, since Loom treats its own sequentially consistent accesses
as acquire-release. Condition variables model parking and wakeup. The standalone
manifest pins Loom 0.7.3,
and its [lockfile](../tests/loom/Cargo.lock) pins all registry dependencies and
their checksums. Set `CARGO_HOME` to a dedicated directory containing the
locked upstream sources. With authorized download access, populate that cache
from the official Cargo registry.

```sh
cargo --config net.offline=false fetch --locked --manifest-path tests/loom/Cargo.toml
```

Run the tests offline using the same Cargo home. Clear `RUSTC_WRAPPER` for
this command so the standalone model uses Cargo's standard test compilation.

```sh
RUSTC_WRAPPER= cargo test --frozen --manifest-path tests/loom/Cargo.toml --target-dir builds/loom
```

Record which harnesses ran, the tool versions, source revision, configuration,
input bounds and exit status. A completed Kani run verifies every requested
harness, and a completed Loom run reports all tests passing. The bookkeeping
model supplies logical page state, valid metadata storage and opaque permanent
type handles. Its transitions start from the states declared in the harnesses.
Actual mappings, typed pool and alias operations, complete slab and large
allocation lifecycles, libc fork callbacks, and the C and C++ interfaces are exercised by the
native fixtures. Hardware enforcement requires compatible hardware and kernel
settings. A timeout, unsupported operation or exhausted verifier process leaves
the corresponding property open.

## Reading results

Build directories retain configuration, tool selection, command output and
source/binary hashes. A completed build has `build-complete.json`; a link alone
does not produce that marker. Drivers with completion fields set them only
after their terminal checks. Failed, interrupted or partial reports cannot
establish a passing suite.

`tests/evidence_check.py` verifies terminal native reports and optional Rust
indirect-call reports. Matrix records must list the requested profiles in order
and reach the matrix completion marker.
`tests/record_verification.py` exports complete native records.
`tests/record_miri.py` exports complete two-model interpreter records
and checks the matching tooling and native source checkpoint. Use fresh output
directories outside tracked source. Preserve the input hashes and archive
results on `internal/restricted-history` for authorized reviewers.

Expected-failure fixtures deliberately trigger contract violations. Their
drivers require the intended diagnostic or signal. A generic process failure
does not establish that the intended protection ran.

## Platform and model limits

Compiler instrumentation, an ELF binary property and active hardware enforcement
are different conditions. Memory protection keys require CPU/kernel support;
Control-flow Enforcement Technology requires compatible execution policy as
well as compiler instructions. Fallback and startup-rejection fixtures exercise
their stated branches without establishing the hardware path.

The gVisor syscall shim models selected responses to native allocator calls.
Miri models mapping, state and futex operations around actual bookkeeping
modules. Neither model executes a deployed gVisor runtime. Miri also does not
execute the native library, kernel protection calls or C++ interfaces.
[MIRI.md](MIRI.md) gives its exact scope.

Passing tests describe the exercised behavior. Foreign pointer validity,
application synchronization, language object lifetimes and the operating
system's contract remain necessary. [HARDENING.md](HARDENING.md) and
[UNSAFE.md](UNSAFE.md) explain those boundaries.
