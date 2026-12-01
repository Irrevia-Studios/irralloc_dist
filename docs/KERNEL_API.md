# Linux interface boundaries

The allocator uses the x86-64 Linux LP64 interface for mapping, fork and
metadata protection. See the [build requirements](BUILD.md#prerequisites) and
[gVisor compatibility contract](GVISOR.md).

| Boundary | Required contract |
| --- | --- |
| Syscalls and futexes | The x86-64 syscall table supplies the selectors. Every variadic scalar occupies a native word. Futexes address live aligned four-byte atomics; waiters recheck their gate after waking. |
| Mapping and protection | Reservations begin with PROT_NONE. Mprotect can fail after changing part of a range; callers must restore required protections or discard unreturned storage. An optional pkey failure does not satisfy enforced MPK. |
| Policy memfd | MFD_NOEXEC_SEAL clears and seals the inode execute bits. FUTURE_WRITE keeps the original writable mapping but rejects new writable shared mappings and prevents later write promotion of new read-only views. DONTFORK removes the writer alias from children. |
| Authority and reclamation | WIPEONFORK requires private anonymous memory. DONTNEED_LOCKED permits eager discard of locked anonymous pages; ordinary DONTNEED remains only the documented compatibility fallback. Reclamation must already own the discarded contents. |
| Permanent guards | GUARD_INSTALL installs page-table guard markers on eligible mappings. The allocator retains its PROT_NONE ranges and bounds the marker footprint; this arrangement does not promise fewer VMAs. |
| Clock and result layouts | The fstatfs buffer covers the native structure with its type field at offset zero. Timespec has two eight-byte fields. CLOCK_MONOTONIC through libc permits the kernel vDSO fast path and its ordinary syscall fallback. |

[tests/libc_abi.c](../tests/libc_abi.c) checks the host libc declarations and
layouts. [tests/kernel_api.c](../tests/kernel_api.c) independently checks the
selectors and layouts against exported kernel UAPI headers. After obtaining and
verifying one official stable source archive, run the focused offline check:

```sh
python3 tests/kernel_api_check.py \
  --kernel-source /path/to/linux-7.3.5 --output builds/kernel-api
```

The output directory must be new. The driver runs only the kernel's header
export target, compiles both interface fixtures and records the source, exported
header and allocator-input hashes. It does not build or boot a kernel. Header
conformance does not establish that the running kernel, emulator or hardware
enforces a feature; native lifecycle and protection fixtures cover those paths
within their recorded execution limits.

Privileged-mode status queries read the monotonic clock for the age and
waste-observation policy. Ordinary status queries return the counters directly.
The native status benchmark measures query latency separately from allocation
latency; allocation throughput requires the workloads in [BUILD.md](BUILD.md).
`tests/status_bench.c` takes a mode (zero for ordinary, one for privileged) and
an iteration count. Compile the same source against each completed production
DSO with `-O2 -fno-builtin`, interleave repeated processes, and use the reported
provider to confirm the selected library. Its 4096-query warmup and mode
activation are outside timing; it also checks status and errno preservation.

When optional metadata-key allocation failed, metadata commitment selects
ordinary mprotect directly. Linux implements mprotect and pkey_mprotect with
key minus one through the same protection helper. Enforced MPK retains its
key-dependent path and fail-closed startup requirement.
