# Linux interface boundaries

irralloc uses x86-64 Linux LP64 for memory mappings, policy, futexes and
process initialization. A compiled header check establishes interface
selectors and data layout. Live kernel and hardware behavior requires a
separate execution check.

| Boundary | Required condition |
| --- | --- |
| Syscalls and futex | Use native-word variadic scalar operands and the x86-64 selectors. Futex addresses refer to live aligned four-byte atomics. Waiters recheck the gate after waking. |
| Mappings and protection | Reservations begin at `PROT_NONE`. An unsuccessful protection call can change part of the range. Required protection must be restored or unreturned storage discarded. Failed metadata commits restore `PROT_NONE` before a retry. |
| Policy memfd | `MFD_NOEXEC_SEAL` clears execution bits and `F_SEAL_EXEC` retains that state. `F_SEAL_FUTURE_WRITE` preserves the original writer while preventing new writable shared mappings and write promotion of new read-only views. `MADV_DONTFORK` excludes the original writer from children. |
| Authority and purge | `MADV_WIPEONFORK` uses private anonymous memory. `MADV_DONTNEED_LOCKED` permits discard of locked anonymous pages whose contents the allocator owns. Ordinary `MADV_DONTNEED` is a specified compatibility retry. |
| Permanent guards | `MADV_GUARD_INSTALL` can add bounded page-table markers to eligible ranges. Inaccessible `PROT_NONE` ranges define the baseline, with no promised VMA reduction. |
| Native structures | The `fstatfs` buffer covers the native structure with its type at offset zero. `timespec` has two eight-byte fields. Libc's `CLOCK_MONOTONIC` interface permits either the vDSO or syscall path. |

With opportunistic key failure the allocator commits metadata through
`mprotect`. Enforced MPK requires key allocation and associated protections.
The detected gVisor mode has specific policy-view and fork exceptions.
[Kernel call sites](../src/os.rs) · [Build requirements](BUILD.md#prerequisites) ·
[gVisor compatibility](GVISOR.md)

## Verify exported UAPI and libc layouts

With an independently verified official Linux source archive, use a fresh
output directory:

```sh
python3 tests/kernel_api_check.py \
  --kernel-source /path/to/linux-7.3.5 --output builds/kernel-api
```

The driver runs the kernel header export target, compiles both interface
fixtures and records header, source and allocator-input hashes. The kernel
source supplies UAPI headers only. Native fixtures separately exercise
mapping and protection on the running platform.
[Kernel fixture](../tests/kernel_api.c) · [Libc fixture](../tests/libc_abi.c)

## Measure status calls separately

`tests/status_bench.c` takes mode 0 for ordinary or 1 for privileged, followed
by an iteration count. Ordinary status returns counters directly. Privileged
status polls the monotonic clock for its age and waste-observation policy.
Compile the same caller against each completed production DSO with
`-O2 -fno-builtin` and confirm the reported provider. Compare interleaved
trials. Activation and 4096 warmup queries occur before timing. The benchmark
checks status and errno preservation. Use an allocation workload to measure
allocator throughput. [Benchmark methods](BENCHMARKS.md)
