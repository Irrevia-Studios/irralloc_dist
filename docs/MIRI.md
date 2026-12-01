# Miri bookkeeping checks

Miri interprets Rust's mid-level intermediate representation to detect selected
undefined behavior (UB), including invalid memory accesses, aliasing violations
and data races. irralloc's harness imports actual allocation bookkeeping modules
and replaces operating-system mapping, state and futex operations with models.
This makes those modules executable under Miri while keeping the native library
and Linux protection paths in the native test suites.

## Toolchain and profile

The pin is nightly-2026-11-28 for x86-64 Linux, Rust 1.102.0-nightly at commit
`c82ce15637153c025d29abbaff6035a177361788`. Use matching Cargo, miri-preview,
rust-src and rust-std. The runner and exporter share this pin from
`tests/miri_check.py`. Install its components without changing the release tools:

```sh
rustup toolchain install nightly-2026-11-28 --profile minimal \
  --component miri,rust-src,rustfmt,clippy --no-self-update
```

The runner finds it under `RUSTUP_HOME/toolchains`, with `~/.rustup` as the
default Rustup home. `--toolchain` or `IRRALLOC_MIRI_TOOLCHAIN` selects an explicit
installation. The source bundle's vendored standard-library dependencies supply
a dedicated offline Cargo home for sysroot setup. They are toolchain components
outside the allocator's frozen local graph.

The `miri` profile in `tests/miri/Cargo.toml` uses optimization level zero, debug
information, debug assertions, overflow checks and unwinding for the host
fixture. Miri supplies its own compiler wrapper and sysroot. Native code-generation
flags for control-flow integrity and hardware entry instrumentation do not apply
to the interpreted executable. Production builds retain their own profile.

## Borrow models and scheduling

Stacked Borrows and Tree Borrows are alternative models of Rust pointer aliasing.
The workflow runs each model in its own job, with 64 scheduling seeds, a positive
trace case and three expected-UB probes. Both jobs must pass. A local invocation
can run both models:

```sh
python3 tests/miri_check.py --seeds 64
```

The common checking flags are:

```text
-Zmiri-strict-provenance
-Zmiri-symbolic-alignment-check
-Zmiri-recursive-validation
-Zmiri-preemption-rate=1
-Zmiri-backtrace=full
-Zmiri-report-progress=1000000
-Zmiri-max-extra-rounding-error
```

Tree Borrows also enables `-Zmiri-tree-borrows` and
`-Zmiri-tree-borrows-implicit-writes`. The corpus uses seeds `0..64` and
`-Zmiri-many-seeds-keep-going`. Aliasing, alignment, data-race, weak-memory and
leak checks remain enabled. Strict-initialization and extra constant-evaluation
checks are enabled. Compile-time layout seed 20261016 is independent of the
scheduling seeds.

Preemption is set to 1.0. More seeds explore more schedules without establishing
exhaustive coverage. Failure/address-reuse probabilities are modeling choices;
forcing every weak compare-exchange to fail can prevent progress.

## Modeled execution

The harness exercises slabs, types, sampling, large ownership tables, mutexes,
references, randomness, division, memory helpers, configuration, geometry,
runtime policy and unsafe-allowance bookkeeping. Its cases include permanent
type/entry placement, quarantine and trim, moving-copy retirement, held shrink
tails, class-bin publication, contention, explicit aliases, nested allowances
and privileged never-reuse transitions. Compiler-assurance cases exercise immutable
selection, record/version independence and registration versus allocation races.
Trusted-access cases exercise both outcomes of the reproducibly seeded lottery
and uncounted slab/sample release, coverage-only counted references and
privileged diagnostic opt-out. The model selects a lottery rate of eight;
native profiles separately cover rate-one checking and corruption diagnostics.
Trace cases select destructive
retirement; corpus seeds select compiler ownership because those process modes
cannot coexist.

The model uses two arenas, a 64 KiB type pool, eight sample slots and shortened
quarantine queues. Adjacent-canary checks run on every eligible release. Its
ordinary slab class has 16384-byte slots and four slots per slab. One hundred
live large entries trigger ownership-table growth from 128 to 256. Native
profiles cover the other size classes and configurations.

Registered page-aligned Rust allocations retain pointer provenance. The pointer
shim uses `with_addr`, and strict-provenance checking remains enabled. The model
checks extents, alignment, writable/mapped state and purge zeroing when pointers
are issued. Shadow page state cannot revoke an already-issued raw pointer.
Modeled unmaps retain Rust backing until cleanup, so they cannot reproduce
kernel access faults. The registry mutex also adds synchronization around modeled
mapping paths. Actual mutex and reference-admission contention tests do not rely
on that registry.

Miri does not execute the native application binary interface, actual mapping
or protection calls, partial kernel unmaps, memory protection keys,
bootstrap/policy/fork registration, statistics FILE output or C++ code. It does
not evaluate native control-flow instrumentation or hardware enforcement.
The production exposed-provenance boundary requires its own caller and operating
system contracts. An interpreter pass cannot establish a full-allocator
absence-of-UB guarantee.

## Diagnostics and completion

Each model's isolated probes contain deliberate use-after-free, conflicting
mutable aliases and non-atomic cross-thread writes. The driver requires the
expected Miri diagnostic as well as a failing exit status. Acceptance of any
probe fails the profile.

Trace probes and positive trace smoke use `MIRI_LOG=trace`, verbose Cargo output
and full backtraces. The multi-seed corpus uses `MIRI_LOG=warn` with the same
checking flags and backtraces. Logging changes diagnostic volume. By default,
the driver retains the first 16 KiB and final 1 MiB of each stream, complete
stream byte counts and SHA-256 hashes, and compressed excerpts.
`--corpus-log-level trace --full-traces` requests full corpus traces; CI retains
bounded excerpts.

Results default to `builds/miri`. Input hashes are checked before completion is
recorded. A positive command must exit successfully and print exactly one full
completion line for a trace run or the requested number of lines for the seed
corpus. Interrupted commands and partial seed prefixes cannot count as passes.
For a two-model export, completion requires 128 positive seed completions, both
positive traces and all six expected-UB rejections.

Completed work can be continued without repeating a valid completed model:

```sh
python3 tests/miri_check.py --models stacked --seeds 64 --output builds/miri
python3 tests/miri_check.py --resume --models tree --seeds 64 --output builds/miri
```

Resume validates source/configuration identity, tool versions and executable
hashes, command/seed coverage, and retained diagnostics. Reports publish
atomically. Incomplete commands run again. `tests/miri_resume_check.py` exercises
continuation rejection rules without treating an interrupted prefix as evidence.

`tests/record_miri.py` exports complete two-model results. It rechecks the release
signature, component hashes, compiler identity and frozen local graphs, and
compares runtime/vendor/build inputs to the supplied native checkpoint. Copied
Miri documentation retains its original licenses alongside the exported record.
Native and interpreter results retain their own source and execution identities.
