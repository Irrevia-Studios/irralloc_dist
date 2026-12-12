# Use irralloc as a Rust global allocator

Choose `irralloc_allocator::Irralloc` if the application can use one
startup-linked `libirralloc.so` on x86-64 Linux. The adapter implements
`core::alloc::GlobalAlloc`. Its runtime uses `core` with `no_std` and has
no Rust dependencies. Its build script uses the host standard library to
select a library search path. Build the allocator DSO separately.
[Platform prerequisites](BUILD.md#prerequisites)

## Build and link

Add the local adapter from the same checkout as the shared library:

```toml
[dependencies]
irralloc-allocator = { path = "/absolute/path/to/irralloc/rust/irralloc-allocator" }
```

Register it once in the application:

```rust
use irralloc_allocator::Irralloc;

#[global_allocator]
static ALLOCATOR: Irralloc = Irralloc;
```

Build the shared library from the allocator checkout:

```sh
BUILD_DIR=build-production python3 build.py
export IRRALLOC_LIB_DIR="$PWD/build-production"
```

From the application directory and the same shell:

```sh
cargo build --release --offline
LD_LIBRARY_PATH="$IRRALLOC_LIB_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ./target/release/application
```

Use an absolute `IRRALLOC_LIB_DIR`. A linker rpath or system loader path
can supply runtime resolution. The executable records a `DT_NEEDED` entry
for `libirralloc.so` and the library requires startup loading. Return pointers
to the allocator that owns them. The native libc and selected C++ runtime
requirements apply to the combined library.

## Allocation and resize

| Rust operation | Behavior |
| --- | --- |
| `alloc` | Aligned native allocation. The request need not be a multiple of alignment. |
| `alloc_zeroed` | Native calloc through alignment 16. Above 16, aligned allocation followed by an exact-extent zero fill. |
| `dealloc` | Typed native free using the same routing identity. |
| `realloc` through alignment 16 | Native realloc. Failure retains the old allocation. |
| `realloc` above alignment 16 | Allocate with the original alignment, copy the smaller requested extent, and free the source only after success. Both allocations can occupy storage during the move. |

Failure returns null through `GlobalAlloc`. Rust allocation APIs can call
their allocation error handler in response. Resize and free require the live
base and its original layout. Supply valid nonzero sizes, satisfy new layout
geometry and hold exclusive access during resize.
[Adapter implementation](../rust/irralloc-allocator/src/lib.rs)

## Routing and fork

A private versioned bridge in the matching DSO interns one random 32-byte
identity for the process. The bridge copies scalar data. It allocates no
user storage and uses the existing DSO domain lock and fork handlers.
All threads share the identity and usually use their assigned arenas.
Small objects occupy permanently separate slabs from generic native and
other typed records. The adapter selects no private region, so its identity
works with private regions disabled. Ordinary class and metadata capacity
still apply, and initialization cannot fall back to generic storage.

Fork retains the identity so inherited allocations stay freeable. Exec starts
a new identity. Cooperative native code can use the same descriptor. The
adapter selects neither per-language-type identities nor compiler access
assurances, and makes no process strictness or reference-mode selection.
Rust lifetimes and payload synchronization remain application obligations.

## Verify a completed build

```sh
python3 tests/wrapper_check.py --build-dir build-production
```

The fixture checks the ELF dependency, a downstream `no_std` consumer, Box,
Vec, threads, zeroing, nine alignments, resize, fork and separation from
generic storage. Run it on a build with private type capacity and budget
disabled to verify the ordinary routing path. Native fault injection confirms
that both resize paths preserve old bytes and size when replacement fails.
The adapter uses all five owned Clippy lint groups with `--no-deps -D warnings`.
The Miri bookkeeping harness covers a separate execution boundary.
[Verification scope](VERIFICATION.md) · [Miri scope](MIRI.md)
