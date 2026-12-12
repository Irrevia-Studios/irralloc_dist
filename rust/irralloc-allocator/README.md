# irralloc-allocator

Select `Irralloc` as the global allocator for a Rust application on x86-64
Linux. The adapter implements `core::alloc::GlobalAlloc` with `no_std` and
no Rust dependencies. It links the matching `libirralloc.so` at startup.

```rust
#[global_allocator]
static ALLOCATOR: irralloc_allocator::Irralloc = irralloc_allocator::Irralloc;
```

Build the library with the repository driver, set `IRRALLOC_LIB_DIR` to the
completed output directory for Cargo, and make the same library available to
the runtime loader. Use a single allocator per address space.

One routing identity per process keeps the adapter's small allocations in
dedicated typed slabs. Rust types share that identity, and the adapter makes
no private-region or compiler-policy selection. Allocation failure returns
null through `GlobalAlloc`.

[Manifest, loading, resize behavior and verification](../../docs/RUST.md)
