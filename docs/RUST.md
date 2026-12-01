# Using irralloc as a Rust global allocator

`rust/irralloc-allocator` implements `core::alloc::GlobalAlloc`, the interface
Rust uses for global heap allocation. It is a `no_std` library, so its runtime
code does not depend on the Rust standard library.
It dynamically links an existing `libirralloc.so`. Its Cargo build script only
selects a library search directory; it does not compile the allocator core.
The build script uses host `std`; the adapter's runtime code uses `core` alone.
The adapter does not instrument the application's own code.
The dynamically linked shared object (DSO) retains its Linux, libc and selected C++ runtime requirements. This is
not a freestanding allocator for targets without that runtime.

Add the local crate to the application's manifest:

```toml
[dependencies]
irralloc-allocator = { path = "/absolute/path/to/irralloc/rust/irralloc-allocator" }
```

Select it once in the application:

```rust
use irralloc_allocator::Irralloc;

#[global_allocator]
static ALLOCATOR: Irralloc = Irralloc;
```

Build the DSO with the combined-LTO driver, then supply its directory while
building and starting the application:

```sh
BUILD_DIR=build-production python3 build.py
export IRRALLOC_LIB_DIR="$PWD/build-production"
```

From the application directory in the same shell:

```sh
cargo build --release --offline
LD_LIBRARY_PATH="$IRRALLOC_LIB_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ./target/release/application
```

Run the Cargo command from the application directory with an absolute
`IRRALLOC_LIB_DIR`. A linker rpath or a system loader configuration can replace
`LD_LIBRARY_PATH`. The adapter creates a startup DT_NEEDED dependency on
`libirralloc.so`; later `dlopen` is unsupported by the DSO's NOOPEN policy.
Use one allocator per address space, including all native dependencies. Pointers
must return to their owning allocator. This crate does not configure another
global allocator or make independently loaded allocators interoperable.

The adapter requests one random 32-byte process routing identity at startup.
The DSO interns it before publishing it for allocation. All threads and adapter
instances use that same identity. Ordinary allocations use each thread's assigned
arena while retaining that shared identity. Ordinary typed routing keeps small objects
in separate slabs from generic native allocation and other typed records;
startup does not call `isolate_type` or select a private region. This is
process-level segregation, with no per-Rust-type identity
or instrumentation of Rust calls/references. GlobalAlloc cannot distinguish safe
from unsafe callers; both use the same routing identity. Rust lifetimes, unsafe
code and payload synchronization remain the application's responsibility.

The adapter uses the existing typed operations internally and a private versioned
descriptor bridge supplied by the matching DSO; use both from the same checkout.
The bridge copies scalar identity data without exposing metadata pointers. Its
initialization is allocation-free and serialized by the DSO's existing domain
lock and fork handlers, with no adapter-local once lock. Initialization never
falls back to generic storage. Private-type count and private-region budget do
not constrain this ordinary routing identity, so the adapter also works with
private regions disabled. Ordinary class capacity and type-metadata limits still
apply. Exhaustion returns null to Rust allocation
APIs, which can invoke the allocation error handler.

Fork inherits the identity, so inherited Rust
allocations remain freeable. New child allocations share that inherited identity;
exec initializes a fresh random identity. This is not a secret authentication
token, and cooperative native code can explicitly use the same descriptor.
The adapter does not enable compiler reference management or strict process policy.

## Allocation behavior

| GlobalAlloc method | Native operation |
| --- | --- |
| alloc | Aligned allocation under the Rust process identity; size need not be an alignment multiple. |
| alloc_zeroed | Native calloc through alignment 16; aligned allocation followed by an exact-extent zero fill above 16. |
| dealloc | Typed native free under the same Rust identity. |
| realloc through alignment 16 | Native realloc, preserving the old allocation on failure. |
| realloc above alignment 16 | Allocate with the original alignment, copy min(old size, new size), then free the original only after success. |

Allocation failure returns null. Rust allocation APIs may invoke their allocation
error handler when they receive null. GlobalAlloc's caller contracts still apply:
nonzero valid sizes, live original base/layout on resize and deallocation, valid
new geometry, and exclusive access while resizing. Over-aligned realloc requires
temporary storage for both allocations; it does not promise an in-place resize.

## Verification

```sh
python3 tests/wrapper_check.py --build-dir build-production
```

The fixture starts a real Rust application using this global allocator, verifies
its ELF dependency, compiles a no_std downstream crate, and exercises Box, Vec,
threads, zeroing, nine alignments, growth and shrink. It also checks one identity
across threads and fork, and page separation from generic native storage. Run
the same fixture with private-type capacity and budget disabled to check that
startup requires no private region. Native mmap fault injection
checks both realloc paths for preservation of the original bytes and allocation
size after a failed replacement. The adapter's five Clippy groups run with
`--no-deps -D warnings`. The bookkeeping Miri model does not execute this adapter or its native DSO calls.
