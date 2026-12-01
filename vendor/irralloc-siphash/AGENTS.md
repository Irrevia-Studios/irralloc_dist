# Borrowed SipHash code

This directory contains a maintained, limited adaptation of upstream siphasher.
It follows a selected-source workflow rather than full-subtree import. Keep the
upstream algorithm and document local safe-decoding, formatting and erasure changes.

Before changing this specific code, read UPSTREAM.md and UPSTREAM.json. Compare
the affected algorithm against the pinned upstream src/common.rs and src/sip.rs,
including initialization, little-endian block/tail decoding, length-byte packing,
two compression rounds and four finalization rounds. Inspect newer upstream
changes for relevant fixes when updating; record the exact source and delta.

Keep no_std and forbid(unsafe_code). Retain explicit zeroize erasure and avoid
Copy/Clone keyed states. Formatting and safe decoding changes are permitted here;
do not alter the algorithm or add variants without an explicit change request.
Retain copyright and both licenses. Validate changes with upstream vectors and
independent differential comparisons, including tails and lengths above 255.
Archive comparison results on `internal/restricted-history` before publishing
changed code. Keep the current source pins and file hashes in UPSTREAM.json.
