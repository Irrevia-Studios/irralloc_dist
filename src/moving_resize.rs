//! Transfer ownership only after allocating and copying a replacement.
#![forbid(unsafe_code)]

#[inline]
pub fn replace(
    requested: usize,
    usable: usize,
    allocate: impl FnOnce() -> Option<usize>,
    copy: impl FnOnce(usize, usize),
    finish: impl FnOnce(bool),
) -> Option<usize> {
    let Some(new) = allocate() else {
        finish(false);
        return None;
    };
    let bytes = requested.min(usable);
    if bytes != 0 {
        copy(new, bytes);
    }
    finish(true);
    Some(new)
}
