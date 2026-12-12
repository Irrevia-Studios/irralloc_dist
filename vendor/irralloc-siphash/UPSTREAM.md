# Borrowed SipHash-2-4

This is a limited source adaptation of
[jedisct1/rust-siphash](https://github.com/jedisct1/rust-siphash), version 1.0.5,
at `83bbc84706053027065cc464de8fd4e17d20637a`. The local package retains only
the 64-bit one-shot implementation. UPSTREAM.json records the source-file
hashes and local changes. COPYRIGHT and
the verbatim upstream COPYING and MIT/Apache-2.0 license texts retain attribution
and permissions.

## Retained algorithm and local changes

| Local code | Upstream source |
| --- | --- |
| State initialization | src/sip.rs, Hasher::reset |
| State::round | src/common.rs, compress! |
| State::absorb | src/sip.rs, Hasher::hash block processing and Sip24Rounds::c_rounds |
| Length/tail packing and finalization | src/sip.rs, Hasher::hash and finish_with_state, Sip24Rounds::d_rounds |

Only the 64-bit one-shot 2-4 path is retained. Streaming, Hash trait shortcuts,
alternate rounds/output sizes, serde and std support are absent. The constants,
operation order, little-endian decoding, length-byte packing and 2/4 round counts
match the selected upstream algorithm. Unsafe pointer loads are replaced with
safe arrays/iterators. The crate requires no_std and forbids unsafe code.

The keyed working state omits Copy and Clone. Drop erases its four words
through upstream zeroize, and initialization erases the temporary decoded key
words. Compiler-created register and spill copies are outside these erasure
operations.

irralloc uses the 2-4 adaptation for canaries. Keys are 128 bits, and the
reserved zero byte leaves 56 variable bits in the stored value. Upstream's
SipHasher documentation discourages cryptographic uses of its implementation.

## Required comparison when this code changes

Read AGENTS.md in this directory. Obtain the exact pinned upstream revision in
a separate checkout and compare affected operations against the mapping above.
Check relevant newer upstream changes when updating the pin; record their
disposition. Algorithm changes require an explicit, documented change request.

Run from the irralloc root after changing the snapshot:

```sh
python3 tests/siphash_check.py --upstream /path/to/rust-siphash \
  --output builds/siphash-comparison
```

The checker validates pinned source hashes and upstream vectors, compares
varied keys/messages against libsodium, and records snapshot hashes. Include
tails, unaligned slices and lengths above 255 in comparisons. Update the local
hash ledger and retain the comparison results on `internal/restricted-history`.
Run the applicable native profiles and interpreter checks.
