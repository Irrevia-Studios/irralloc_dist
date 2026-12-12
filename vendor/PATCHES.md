# Maintained vendor changes

| Source directory | Upstream revision | Installed revision |
| --- | --- | --- |
| `strength-reduce` | `10c15455b0ed5e92446973609fa16265d58c8fff` | `b1af83c9bbe8e9eaeb144016d1321d1953f22e8b` |
| `stream-ciphers` | `1e55920c40f6a87dc290739f9c0cb8b386618e56` | `d094f9248065cf4c93d54e0765b2744ec02b7a61` |
| `universal-hashes` | `c7afcf396f3795d79f13b5979f3948beb83834be` | `47d78da45b719912718a9af38f3f0b5cf4c8009e` |
| `security-audit-skill` | `b76cf16b6b6b9d386f37ca15dbc8b4d292c9a7f6` | `954eaeb1c96788ca0f172ee5b6fe2c1888874d93` |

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
from `83bbc84706053027065cc464de8fd4e17d20637a`. It decodes input through
safe arrays and iterators and erases keyed state with upstream zeroize.
See the [source mapping](irralloc-siphash/UPSTREAM.md).

## Security audit tooling

The review instructions describe operator-managed execution and optional
delegation. The source ledger lists the changed files.
[Security audit tooling ledger](SECURITY_AUDIT_SKILL.json)

The [allocator dependency ledger](PROVENANCE.json) records the source trees,
local files and selected crate versions. Historical import and verification
records are on `internal/restricted-history`.
