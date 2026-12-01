# irralloc-allocator

`Irralloc` supplies Rust's global heap-allocation interface,
`core::alloc::GlobalAlloc`, through a startup-linked
`libirralloc.so`. The adapter is no_std and adds no Rust dependencies. Build the
native library with the repository's combined-LTO driver before linking an app.

```rust
#[global_allocator]
static ALLOCATOR: irralloc_allocator::Irralloc = irralloc_allocator::Irralloc;
```

Set `IRRALLOC_LIB_DIR` to the completed library directory during Cargo builds;
configure the dynamic loader to find the same library at process startup. Use
one allocator per address space. Allocations share one random process identity
and separate slabs through internal typed calls, without automatic private-region
selection or per-language-type instrumentation. See [Rust integration](../../docs/RUST.md) for loading,
alignment, failure behavior, platform requirements and executable checks.
