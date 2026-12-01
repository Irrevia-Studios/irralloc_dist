# gVisor runtime compatibility

The default build permits specific missing Linux features only after recognizing
the official `/proc/gvisor/kernel_is_gvisor` marker for the gVisor runtime. The same binary uses ordinary
Linux requirements everywhere else. `CONFIG_GVISOR_COMPAT=false` disables the
exceptions for deployments requiring those Linux features unconditionally.
The marker must be a non-symlink file on procfs containing exactly `gvisor\n`.
The first result is cached. Missing features, uname text and environment
variables do not select this mode. Enable the `--gvisor-marker-file` runtime
option so the runtime exposes that marker. Naming and
attribution are covered by [the trademark notice](../trademarks.md).

```sh
CARGO_NET_OFFLINE=true BUILD_DIR=build-production python3 build.py
python3 tests/gvisor_check.py --build-dir build-production
```

## Explicit exceptions

| Linux requirement | Detected-runtime exception | Retained behavior and limit |
| --- | --- | --- |
| MFD_NOEXEC_SEAL / F_SEAL_EXEC | Retry memfd creation without NOEXEC only after EINVAL; permit a missing execution seal. | CLOEXEC, ALLOW_SEALING and sizing remain required. The inode's execution permission is not sealed. |
| F_SEAL_FUTURE_WRITE | Accept absent enforcement only after a fresh writable-mapping probe demonstrates it. | Existing seals and shared/read-only views remain. The kernel does not prevent a new writable policy view. No payload is written by the probe. |
| MADV_WIPEONFORK | Accept EINVAL and clear private policy authority in the registered libc child callback. | The parent's private authority is unchanged. Raw fork/clone does not receive the ordinary Linux authority-wipe guarantee. |
| MADV_DONTNEED_LOCKED | Retry EINVAL using MADV_DONTNEED. | Retry must succeed; failure remains fatal. |
| MPK | Opportunistic protection may use ordinary mprotect after pkey allocation fails. | CONFIG_ENFORCE_METADATA still requires MPK and aborts with a diagnostic naming that requirement. |

Each used exception emits a diagnostic once per process-family snapshot.
Other errors remain fatal. MADV_DONTFORK, checked mapping geometry, allocation
ownership, type segregation, references, canaries, zeroing and quarantine remain
required. Outside this detected, enabled mode the ordinary Linux failures remain
fatal. Accepting a seal bit alone does not establish its enforcement.

Privileged modification of the proc marker or mount environment is outside the
detection trust boundary. The runtime and its procfs mount are trusted.

This mode does not provide the ordinary kernel-enforced policy-view or raw-clone
authority isolation. Programs running under it must use the registered libc fork
path after allocator initialization; raw fork/clone and fork during bootstrap
are outside its supported authority contract. A child must not try to recreate
the excluded writer mapping or modify shared policy through another mapping.
Do not treat this cooperative policy restriction as protection against arbitrary
syscalls in a hostile child. Enforced MPK is a separate requirement and is never
satisfied by the compatibility exception or compiler instrumentation.

## Clock and metadata call contracts

Privileged-mode activation and status queries call the libc
`clock_gettime(CLOCK_MONOTONIC, ...)` interface. Ordinary status queries do not
read the clock. The x86-64 LP64 result is a 16-byte, 8-byte-aligned `timespec`
with two signed 64-bit fields; the clock selector is a 32-bit integer. A failed
libc call or a negative seconds result is fatal. The allocator does not resolve
or call a vDSO symbol itself.

When optional protection-key allocation fails, metadata commits use
`mprotect`. Enforced MPK requires successful key allocation at startup.

## Native regression model

`tests/gvisor_check.py` uses an x86-64 syscall shim to exercise each compatibility
exception, disabled mode, invalid markers, unrelated errors, reference
reclamation and libc-fork policy checks. It also requires the enforced-MPK
diagnostic. These fixtures model runtime responses around native allocator
calls. Deployment requires a gVisor runtime exposing the marker and honoring
the supported mapping and fork contracts.

The shim also intercepts the libc clock symbol. It checks a successful result,
native syscall forwarding, errors and negative seconds during activation and
status queries, and verifies that ordinary status makes no clock call. When
key allocation fails, successful allocation must make no `pkey_mprotect` call.
`tests/libc_abi.c` checks the installed headers' clock signature and layout.
The fixtures run on native Linux with syscall and libc shims.
