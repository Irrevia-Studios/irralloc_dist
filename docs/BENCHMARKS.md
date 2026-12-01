# Measuring allocator workloads

irralloc's allocation cost depends on size, type identity, thread contention,
canary selection, sampling and retained references. A benchmark supports a
decision only when it represents the application's allocation pattern and uses
comparable builds.

## Compare two builds

Build the baseline and candidate with the same compiler, CPU target, layout seed
and configuration except for the option being compared. Use fresh output
directories. For a controlled canary-backend comparison:

```sh
export IRRALLOC_LAYOUT_SEED=14743705395120741649
CONFIG_CANARY_BACKEND=chacha BUILD_DIR=builds/bench-chacha python3 build.py
BUILD_DIR=builds/bench-siphash python3 build.py
python3 tests/benchmark.py --vary-canary-backend \
  --baseline-dir builds/bench-chacha --current-dir builds/bench-siphash \
  --output builds/bench-comparison
```

The runner loads the selected libraries and compares generic and typed requests
with one and four threads. Retain all trials, build configuration, library hashes
and host/affinity information with any reported median. Shared-host variation,
thread startup and payload work can affect elapsed time.

A loop such as `free(malloc(4))` measures a narrow immediate-reuse path. Compile
its caller so allocation calls remain observable, confirm the linked allocator,
and inspect the generated loop. Such a result cannot predict large-object
resizing, sparse typed allocation, contention or reference-held memory use.

## Inspect executed bookkeeping

`tests/profile_counts.py` collects compiler counters from an instrumented build.
[BUILD.md](BUILD.md#compiler-counter-inspection) gives the commands and output
requirements. Counters include startup and can share an update site after
inlining. They measure executed counter events rather than retired instructions
or cycles. Instrumented timings include counter overhead.

Memory comparisons should distinguish reserved virtual address space, current
resident memory and peak resident memory. Permanent type placement and arena
sharding can increase sparse-object fragmentation even when free pages are
purged. [CONFIGURATION.md](CONFIGURATION.md) describes the relevant bounds.
