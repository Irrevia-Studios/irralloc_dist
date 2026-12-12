# Verify Rust bookkeeping with Miri

Miri interprets Rust intermediate representation to detect selected undefined
behavior (UB), including invalid memory use, aliasing violations and data races.
The irralloc harness imports real bookkeeping modules and models mapping,
state and futex boundaries. Use native tests to verify the deployed DSO,
kernel protections and C/C++ interfaces.

## Run the pinned interpreter

The runner and exporter share nightly-2026-12-12 for x86-64 Linux, Rust
1.102.0-nightly at `cb1dc3302d6e598161c726988f4a6257fe5f2a74`. Keep the
interpreter and release tools separate.

```sh
rustup toolchain install nightly-2026-12-12 --profile minimal \
  --component miri,rust-src,rustfmt,clippy --no-self-update
python3 tests/miri_check.py --seeds 64
```

The runner looks in `RUSTUP_HOME/toolchains`, defaulting to `~/.rustup`.
Use `--toolchain` or `IRRALLOC_MIRI_TOOLCHAIN` to select an explicit install.
Match Cargo, miri-preview, rust-src and rust-std. Sysroot setup uses its
own offline Cargo home with the source bundle's vendored std dependencies.
Those are separate from the allocator graph. The `miri` Cargo profile uses
optimization level zero, debug info/assertions, overflow checks and unwind
behavior for the host interpreter. Native CFI and CET flags apply in their
separate compilation profile.
[Harness manifest](../tests/miri/Cargo.toml) · [Runner pin](../tests/miri_check.py)

## Check both borrow models

Stacked Borrows and Tree Borrows model pointer aliasing. CI runs each in a
separate job with 64 scheduling seeds, one positive trace and three expected-UB
controls. Both jobs must complete. The common flags are:

```text
-Zmiri-strict-provenance
-Zmiri-symbolic-alignment-check
-Zmiri-recursive-validation
-Zmiri-preemption-rate=1
-Zmiri-backtrace=full
-Zmiri-report-progress=1000000
-Zmiri-max-extra-rounding-error
```

Tree Borrows adds `-Zmiri-tree-borrows` and
`-Zmiri-tree-borrows-implicit-writes`. The corpus explores seeds `0..64` by
default with `-Zmiri-many-seeds-keep-going`. Aliasing, alignment, race,
weak-memory and leak checks remain enabled. Strict-init and extra const-eval
checks are enabled. Layout seed 20261016 is a separate compiler option.
Increasing scheduling seeds increases explored schedules without establishing
exhaustiveness.

## Interpret the model boundary

| What runs | Verification scope |
| --- | --- |
| Slab, type, sample and large bookkeeping | Permanent type/entry placement, quarantine, trim, recycled storage and large-table growth. |
| Owner, counted references and resize | Held extents, moving-copy retirement, state changes and release. Trace cases use destructive retirement and corpus seeds use compiler ownership. |
| Type and process state | Claim registration versus allocation, checked record selection, alias and allowance bookkeeping, and privileged address retirement. |
| Mutex and related primitives | Modeled scheduling of real mutex and admission code, random streams, geometry, division and memory helpers. |

The fixture has two arenas, a 64 KiB type pool, eight sample slots and reduced
quarantine. Adjacent tags are checked on every eligible release. One common
slab configuration has four 16384-byte slots. A hundred live large entries
trigger growth from 128 to 256 entries. Trusted-access cases use a lottery
rate of eight and cover both outcomes, uncounted slab/sample release,
coverage-only references and privileged override. Native profiles cover
other sizes, explicit rate-one checks and additional diagnostics.

The OS model issues pointers with preserved provenance through `with_addr`.
It checks modeled extent, alignment and state at issuance. Its registry
retains Rust backing until cleanup and adds synchronization to mapping
paths. It cannot revoke an issued raw pointer or reproduce a kernel fault.
The real mutex and admission contention tests have independent paths.
Bootstrap, actual map/protect/unmap, MPK, fork callbacks, FILE output,
hardware enforcement and the native ABI remain outside interpreter
execution. [Native and model scope](VERIFICATION.md)

## Accept only a completed report

Require the intended UB diagnostic and failing exit for each isolated
use-after-free, alias and data-race control. Positive commands must exit
successfully and emit exactly the expected completion lines. A full two-model
record has 128 positive seed completions, two positive traces and six
expected-UB rejections. A partial prefix leaves the profile incomplete.

Trace cases use `MIRI_LOG=trace` and verbose Cargo output. Corpus runs
normally use `MIRI_LOG=warn` and the same checking flags. Retained logs
default to the first 16 KiB and last 1 MiB of each stream, with full byte
counts and SHA-256 hashes. `--corpus-log-level trace --full-traces` retains
full corpus logs and can consume substantial disk. CI retains excerpts.

Continue a completed model without rerunning it:

```sh
python3 tests/miri_check.py --models stacked --seeds 64 --output builds/miri
python3 tests/miri_check.py --resume --models tree --seeds 64 --output builds/miri
```

Resume checks identical source and settings, matching tool versions and hashes,
coverage of the recorded seeds and intact diagnostics. Reports publish
atomically. Incomplete commands run again.
[Resume checks](../tests/miri_resume_check.py)

Use [record_miri.py](../tests/record_miri.py) to export both completed
models. It checks the nightly manifest signature's pinned SHA-256 before
GnuPG verifies the manifest. It also verifies the component hashes, local
graphs and matching native checkpoint inputs. Exported upstream documentation
keeps its adjacent licenses. Native and interpreter records keep their own
source and execution identities.
