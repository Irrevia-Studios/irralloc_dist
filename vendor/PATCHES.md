# Maintained vendor changes

| Source directory | Upstream revision | Installed revision |
| --- | --- | --- |
| `strength-reduce` | `10c15455b0ed5e92446973609fa16265d58c8fff` | `b1af83c9bbe8e9eaeb144016d1321d1953f22e8b` |
| `stream-ciphers` | `6ed73d673f46fcc33fde29c861e232e5568e8c7c` | `fba3d85383743b440df92b9b56592ccf0e7c5978` |
| `universal-hashes` | `aa3e157dfc8ac72a796de3a78147151af698b6a7` | `bb667654fdd8fbf0f1f79076ec3f96f24009105b` |
| `security-audit-skill` | `c1c8a8c1471069fb0e188eeaff69b8e8db6564a8` | `fd1b332177fef6930687327a3179c69d9a09b4f7` |

## strength_reduce

`src/lib.rs` and `src/long_division.rs` use primitive associated `MAX`
constants. The general 128-bit division helpers and `U64_MAX` compile only
in tests. The public divider types use the specialized max-numerator routines.

## ChaCha20 and Poly1305

`stream-ciphers/chacha20/Cargo.toml` and
`universal-hashes/poly1305/Cargo.toml` omit the x86 `cpufeatures` dependency.
Each crate's `src/lib.rs` requires its upstream software backend through
`chacha20_backend="soft"` or `poly1305_backend="soft"`.

## SipHash-2-4

The limited snapshot in `irralloc-siphash` selects the one-shot 2-4 path
from `e8130b79b7c8dfb9a0add4f0ec14b43c6b5d1fc8`. It decodes input through
safe arrays and iterators and erases keyed state with upstream zeroize.
See the [source mapping](irralloc-siphash/UPSTREAM.md).

## Security audit tooling

The review instructions and report schema support operator-managed execution
and optional delegation. The source ledger lists the changed files.
[Security audit tooling ledger](SECURITY_AUDIT_SKILL.json)

The [allocator dependency ledger](PROVENANCE.json) records the source trees,
local files and selected crate versions. Historical import and verification
records are on `internal/restricted-history`.
