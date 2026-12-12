# Deploying irralloc under gVisor

The default build accepts a narrow set of kernel differences when it detects
the official gVisor proc marker. Enable the runtime's `--gvisor-marker-file`
option so the allocator can read `/proc/gvisor/kernel_is_gvisor`. The file
must be on procfs, must be opened without following a symlink and must contain
exactly `gvisor\n`. The allocator caches the detection result. A trusted runtime
and procfs mount are prerequisites.

`CONFIG_GVISOR_COMPAT=false` retains ordinary Linux requirements in every
environment. Uname text, environment variables and individual missing
features do not select compatibility. [Trademark notice](../trademarks.md)

| Interface | Detected-runtime exception | Deployment consequence |
| --- | --- | --- |
| `MFD_NOEXEC_SEAL` and `F_SEAL_EXEC` | Retry memfd without NOEXEC after `EINVAL` and accept a missing execution seal. | CLOEXEC, ALLOW_SEALING and sizing remain required. Execute bits may be unsealed. |
| `F_SEAL_FUTURE_WRITE` | Use a fresh writable-mapping probe before accepting absent enforcement. The probe writes no data. | A new writable policy view may be possible. Existing required seals and mapping contracts still apply. |
| `MADV_WIPEONFORK` | Accept `EINVAL` and clear private authority in the registered libc child callback. | Use libc fork after initialization. Raw fork or clone loses the kernel authority-wipe guarantee. |
| `MADV_DONTNEED_LOCKED` | Retry `EINVAL` using `MADV_DONTNEED`. | The retry must succeed. |
| Memory protection keys | Opportunistic key failure can use ordinary `mprotect`. | Enforced MPK remains a startup requirement and has a specific failure diagnostic. |

Each used exception reports once per process-family snapshot. Unrelated
errors remain fatal. Write-alias fork exclusion, checked geometry,
allocator ownership, type separation, references, canaries, erasure and
quarantine keep their normal contracts. Programs must respect the cooperative
policy-view restrictions. Recreating writable views, raw fork/clone and fork
during bootstrap are outside the supported authority contract. Enforced MPK
requires actual support. [Kernel calls and marker detection](../src/os.rs) ·
[Policy mappings](HARDENING.md#metadata-and-policy-mappings)

## Check the native shims

```sh
CARGO_NET_OFFLINE=true BUILD_DIR=build-production python3 build.py
python3 tests/gvisor_check.py --build-dir build-production
```

The native regression driver uses syscall and libc shims on Linux. It checks
recognized and invalid markers, disabled mode, each allowed exception,
unrelated errors, reference reclamation, libc-fork policy and the enforced-MPK
diagnostic. This checks the allocator's response to modeled kernel results.
A deployment still requires the actual runtime, marker and supported
mapping/fork behavior.

The clock shim checks `clock_gettime(CLOCK_MONOTONIC, ...)` on activation and
privileged status. The selector is a 32-bit integer and the LP64 result is a
16-byte, 8-byte-aligned structure with signed 64-bit fields. A call failure
or negative seconds is fatal. Ordinary status reads no clock. The allocator
uses libc's interface for the vDSO path, and after optional key allocation
fails it uses `mprotect` without `pkey_mprotect`. [Libc ABI fixture](../tests/libc_abi.c) ·
[Kernel interface scope](KERNEL_API.md)
