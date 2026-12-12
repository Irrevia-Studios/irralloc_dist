# Compare allocator workloads

Use measurements from a workload that resembles the allocation pattern under
review. Record sizes, type identities, threads, reuse interval and whether
references retain storage. Compare builds on the same host, with the same
tools and layout seed. Vary the configuration under review and keep the
other settings fixed. Record all trials, binaries, effective options, CPU
affinity and host load along with any summary.

## Compare canary backends

```sh
export IRRALLOC_LAYOUT_SEED=14743705395120741649
CONFIG_CANARY_BACKEND=chacha BUILD_DIR=builds/bench-chacha python3 build.py
CONFIG_CANARY_BACKEND=siphash BUILD_DIR=builds/bench-siphash python3 build.py
python3 tests/benchmark.py --vary-canary-backend \
  --baseline-dir builds/bench-chacha --current-dir builds/bench-siphash \
  --output builds/bench-comparison
```

The runner compares generic and typed calls with one and four threads.
Check which library provides the allocation symbols. A tight immediate-reuse
loop can weight a single fast path and may be optimized away without an
observable call. Large resizing, reference retention and contention require
their own workloads. [Benchmark driver](../tests/benchmark.py)

## Compare reuse and claimed access properties

Use completed production builds with the same settings, allowing
`CONFIG_CANARY_CACHE` to vary when measuring the cache.

```sh
python3 tests/reuse_benchmark.py \
  --build baseline=/path/to/baseline-production \
  --build current=/path/to/current-production \
  --output builds/reuse-comparison --trials 7
```

The driver interleaves builds and compares generic, known typed and fully
assured typed operations. The fully assured workload explicitly registers
`TYPED_ALLOC_ACCESS_ALL`. It uses manual process ownership and no allocator
reference calls for assured records. Normal Rust global allocation makes no
such registration. Modes one and two isolate the cost of claims from the
typed entry. Keep ordinary 1-in-10000 lotteries for representative default
behavior. [Claims and check selection](TRUSTED_ACCESS.md)

Defaults cover sizes 0, 16, 128, 500 and 4096, one or four threads and batch
sizes one or 64. Each worker warms up with 16384 pairs and times 65536,
configurable through `--operations`. Nonzero payload writes touch the first
and last byte. Thread setup and registration are outside timing. API modes
run adjacent with alternating order. Retain raw trials, median, quartiles,
range and the verified symbol provider. [Reuse driver](../tests/reuse_benchmark.py)

## Attribute differences to observable work

For compiler counters use the [diagnostic build procedure](BUILD.md#compiler-counter-inspection).
The counters can include startup and share update sites after inlining.
They count executed events, and the instrumented timing includes counter
overhead.

Report reserved virtual address space, resident memory and peak resident
memory separately. A build can purge pages while preserving permanent
type placement. Sparse type/arena combinations affect fragmentation even
when reserved space stays constant. Shared-host variation can dominate
small timing differences. [Allocation geometry](CONFIGURATION.md)
