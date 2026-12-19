//! Check moving-realloc ownership and copy ordering at an arbitrary offset.

#[path = "../../src/moving_resize.rs"]
mod moving_resize;

use core::cell::Cell;

#[kani::proof]
fn moving_resize_has_one_completion_and_preserves_a_failed_owner() {
    let original: u8 = kani::any();
    let new_requested: usize = kani::any();
    let old_requested: usize = kani::any();
    let offset: usize = kani::any();
    let succeeds: bool = kani::any();
    let supplied = succeeds.then_some(1);
    let stage = Cell::new(0);
    let live = Cell::new(true);
    let old = Cell::new(original);
    let replacement = Cell::new(None);
    let bytes = new_requested.min(old_requested);

    let result = moving_resize::replace(
        new_requested,
        old_requested,
        || {
            assert_eq!(stage.replace(1), 0);
            supplied
        },
        |address, length| {
            assert_eq!(stage.replace(2), 1);
            assert_eq!(supplied, Some(address));
            assert!(live.get());
            assert_eq!(length, bytes);
            assert!(length > 0);
            if offset < length {
                replacement.set(Some(old.get()));
            }
        },
        |retire| {
            let before = if succeeds && bytes != 0 { 2 } else { 1 };
            assert_eq!(stage.replace(3), before);
            assert!(live.get());
            assert_eq!(retire, succeeds);
            if retire {
                live.set(false);
                old.set(0);
            }
        },
    );

    assert_eq!(stage.get(), 3);
    assert_eq!(result, supplied);
    assert_eq!(live.get(), !succeeds);
    assert_eq!(
        replacement.get(),
        (succeeds && offset < bytes).then_some(original)
    );
    if !succeeds {
        assert_eq!(old.get(), original);
    }
}
