# Verify irralloc by execution boundary

Choose the check that can exercise the claim. A native DSO test, a
standalone sanitizer fixture and a modeled Rust schedule cover different
parts of the allocator. Record the exact source, build profile, tools,
environment and terminal result.

| Claim under review | Select |
| --- | --- |
| C/C++ ABI, allocator ownership, kernel protections or real startup | Completed native build and targeted fixtures. |
| Configuration or compiler/link behavior | Native matrix and its independent LTO/CFI or optimization controls. |
| Installed package payload | Package build and the installed consumer, ELF and notice checks. |
| Rust aliasing, provenance and modeled bookkeeping | Both pinned Miri borrow models. |
| Rust host memory bounds, lifetime, leaks or mutex handoff | Dedicated ASan/LeakSanitizer or TSan fixtures below. |
| A bounded arithmetic/state property or a concurrent interleaving | An applicable Kani harness or locked Loom test. |

CI runs trusted `master` pushes. Native, distribution, lint, Miri and
allocator verification jobs have separate scopes. Both Miri jobs must
pass for the workflow to pass. Package publication depends on its distro
jobs. [CI scope](CI.md) · [Miri](MIRI.md)

## Native profiles and consumers

Use the [required toolchain and profiles](BUILD.md) and a completed build:

```sh
BUILD_DIR=build-production python3 build.py
python3 verify.py --build-dir build-production
python3 tests/review_check.py --build-dir build-production
python3 tests/refcount_check.py --build-dir build-production
python3 tests/wrapper_check.py --build-dir build-production
```

Select the focused drivers for the changed path. The optimized UB profile
uses `CONFIG_RUST_UB_CHECKS=true` and a separate output directory.
[packaging/check.py](../packaging/check.py) checks the exact selected build,
a nineteen-profile native matrix, libc++ production and optimized UB, and
a standalone optimized-UB profile without global C++ replacements.
The tiny type-pool and unsupported enforced-MPK scenarios use specific
checks and rejection expectations. `tests/lint_check.py --output builds/lint`
targets owned libraries and separately formats standalone fixtures.
Cargo's default integration-test harness is outside this custom native route.

## AddressSanitizer and LeakSanitizer

```sh
python3 tests/asan_check.py --rust-root "$IRRALLOC_RUST_ROOT" \
  --llvm-root "$IRRALLOC_LLVM_ROOT" --output builds/asan
```

Use verified pinned compilers and a fresh directory. The suite compiles the
bookkeeping model as a native host executable with ASan, alongside
zero-scan and padding fixtures. Shadow-memory state follows modeled
mapping permissions and marks selected out-of-bounds regions. A shrink
check restricts processing to the newly released tail and separate metadata.
Other live suballocations can share host backing with selective bounds checks.

Positive cases include reference retention through the final release.
Negative controls cover host bounds/lifetime, slab padding and adjacent
slots, sample guards, retirement and large-tail shrink. Require the
intended diagnostic. CI adds `--leak-check`, with positive cleanup
and a specific expected leak report. Local leak checks require process
tracing support. Host-model results do not establish native DSO lifetime
or kernel enforcement. [ASan driver](../tests/asan_check.py)

## ThreadSanitizer

```sh
python3 tests/tsan_check.py --rust-root "$IRRALLOC_RUST_ROOT" \
  --llvm-root "$IRRALLOC_LLVM_ROOT" --output builds/tsan
```

This fixture imports the production mutex, atomic handoff and Linux futex
wrappers. One owner holds the lock until a worker reaches the wait path.
The workers update a guarded shared payload and the final value is checked.
The wait counter uses relaxed operations and provides no payload
synchronization. A separate intentional two-writer race must report the
expected control diagnostic. The driver rebuilds the thread-instrumented
Rust standard library offline from signed rust-src and its vendored
dependencies. This exercises the mutex in a host process independent of
the allocator DSO and the bookkeeping model. [TSan driver](../tests/tsan_check.py)

## Rust verification with Kani and Loom

Routine proof commands omit heavy Kani harnesses. For a heavy harness,
state the expected RAM, temporary disk and runtime, including unknown
estimates, and obtain explicit approval for that harness. Keep heavy
harnesses out of CI and default commands. Update the guidance when
implementing one. [Canonical instructions](../AGENTS.md)

### Kani proofs

Verify the official archive against the [Kani pin](../tests/kani/toolchain.json).
Check the matching Rust manifest's signature file against its pinned SHA-256
before GnuPG verifies the signature. Verify compiler components against the
signed manifest before extraction. Check `kani --version`. Use a separate
release compiler for native builds and Loom.

```sh
python3 tests/kani_check.py --output builds/kani
```

For the manually extracted release set `KANI_RELEASE` and `KANI_RUST` to the
two installation roots:

```sh
PATH="$KANI_RUST/bin:$KANI_RELEASE/bin:$PATH" \
  LD_LIBRARY_PATH="$KANI_RUST/lib:$KANI_RUST/lib/rustlib/x86_64-unknown-linux-gnu/lib" \
  python3 tests/kani_check.py --driver "$KANI_RELEASE/bin/kani-driver" --output builds/kani
```

The driver selects extended and compact geometry and page-rounded large
geometry, plus the slab metadata variants. The table describes the
properties under their harness assumptions.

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
| `bookkeeping` | One-slot slab allocation and exhaustion, capacity accounting with a guard and a trailing partial slab, all 49 slab metadata layouts at a 64 MiB class-region extent with and without nonces, sampled-page ownership and retirement in a two-slot pool, and large lookup through a tombstone in a four-entry table. |
| `type_registry` | An aligned range must fit within the published high-water mark. Exhaustion and failed page commitment preserve the previous extent. Fresh reference arrays are sized and indexed for 1–256 slots. Recycling two 256-slot arrays clears their links and leaves the 255-slot list separate. Repeated descriptors keep their first owned canonical text, and two entry versions get different slab bins. The model provides a two-page logical pool with backing storage for accesses within the first page. |

The type registry proof raises the modeled `memcmp` loop bound for the full
digest. The harnesses provide specific starting states and bounded storage.
The actual kernel, native callbacks and complete allocator lifecycles need
native fixtures. [Proof driver](../tests/kani_check.py)

### Loom schedules

The standalone manifest pins Loom 0.7.3 and the
[lockfile](../tests/loom/Cargo.lock) pins its dependency checksums. Set
`CARGO_HOME` to a dedicated directory for the verifier. With authorized
network access, populate it from the registry once, then run from that
same cache offline:

```sh
RUSTC_WRAPPER= cargo --config net.offline=false fetch --locked --manifest-path tests/loom/Cargo.toml
RUSTC_WRAPPER= cargo test --frozen --manifest-path tests/loom/Cargo.toml --target-dir builds/loom
```

The tests model competing claim masks versus first use, private runtime
selection and exactly one final reclamation for both reference models.
Other tests exercise the production futex gate with two contending handoffs,
fork lock order and two moving-resize shards drained before reopen. Those
schedule models explore up to two preemptions. Condition variables model
parking and wakeup. The resize fixture checks requested sequential
consistency at each atomic site and supplies a modeled total order
because Loom internally treats its sequentially consistent operations
like acquire-release. [Loom fixtures](../tests/loom/tests)

## Read a completed report

- Confirm the build marker, actual configuration, tool and source/binary
  hashes. The completion marker follows the required inspections.
- Check the ordered requested profiles and each terminal result.
  [evidence_check.py](../tests/evidence_check.py) checks native and optional
  Rust CFI records. [record_verification.py](../tests/record_verification.py)
  exports completed native evidence.
- Record completed Kani variants, assumed inputs and bounds, and the
  completed Loom schedules. Report a timeout or unsupported operation as
  incomplete evidence. An expected-failure fixture must produce its
  intended signal or diagnostic.
- For a Miri export, require both completed models and matching inputs.
  [record_miri.py](../tests/record_miri.py) checks the native source
  checkpoint. Keep archived outcomes in `internal/restricted-history`
  for authorized reviewers.

A binary's instrumentation, its ELF properties and hardware enforcement
are separate observations. The gVisor syscall shim models selected
native-call responses, and Miri models bookkeeping boundaries. An active
runtime, MPK or CET path requires the corresponding supported environment.
Caller pointer validity, object lifetime and synchronization remain part of
the deployment contract. [Protection limits](HARDENING.md) ·
[Unsafe boundaries](UNSAFE.md)
