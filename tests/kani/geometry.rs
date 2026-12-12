//! Verify small-size selection and request adjustment for the modeled configuration.
//! Pass `--cfg=compact_geometry` through `RUSTFLAGS` to select compact classes.

#[allow(
    dead_code,
    unused_imports,
    reason = "The harness selects small geometry."
)]
#[path = "../../src/geometry.rs"]
mod geometry;

#[allow(
    dead_code,
    reason = "Only arithmetic and range checks run in the geometry harness."
)]
#[path = "../../src/os.rs"]
mod os;

mod config {
    pub const EXTENDED_SIZE_CLASSES: bool = !cfg!(compact_geometry);
    pub const N_ARENA: usize = 4;
    pub const CLASS_REGION_SIZE: usize = 34_359_738_368;
    pub const MAX_SMALL: usize = if EXTENDED_SIZE_CLASSES {
        1 << 17
    } else {
        1 << 14
    };
    pub const CANARY: usize = if EXTENDED_SIZE_CLASSES { 8 } else { 0 };
    pub const LARGE_SIZE_CLASSES: bool = !cfg!(page_sized_large);
    pub const ENFORCE_METADATA: bool = false;
    pub const GVISOR_COMPAT: bool = false;
    pub const KERNEL_GUARDS: bool = false;
    pub const LABEL_MEMORY: bool = false;
    pub const SEAL_METADATA: bool = false;
    pub const WARNINGS_ARE_ERRORS: bool = false;
}

#[allow(
    dead_code,
    reason = "Small geometry does not use the reciprocal dividers."
)]
mod division {
    pub struct Divider32;
    pub struct Divider64;
}

mod random {
    pub struct Random;

    impl Random {
        pub fn uniform(&mut self, _: usize) -> usize {
            unreachable!("geometry does not draw mapping hints");
        }
    }
}

mod state {
    pub fn metadata_key() -> i32 {
        unreachable!("geometry does not open metadata");
    }
}

#[kani::proof]
fn small_class_is_the_first_that_fits() {
    let request: usize = kani::any();

    match geometry::small_class(request) {
        Some(class) => {
            assert!(request <= config::MAX_SMALL);
            assert!(class < geometry::CLASSES);
            assert!(geometry::SIZES[class] >= request);
            if class != 0 {
                assert!(geometry::SIZES[class - 1] < request);
            }
        }
        None => {
            assert!(request > config::MAX_SMALL);
        }
    }
}

#[kani::proof]
fn adjusted_request_accounts_for_the_canary_without_wrapping() {
    let request: usize = kani::any();
    let adjusted = geometry::adjusted(request);

    assert_eq!(adjusted.is_some(), request <= usize::MAX / 2);
    if let Some(size) = adjusted {
        let overhead = if (1..=config::MAX_SMALL).contains(&request) {
            config::CANARY
        } else {
            0
        };
        assert!(size >= request);
        assert_eq!(size - request, overhead);
    }
}

#[kani::proof]
fn rounding_returns_the_least_representable_multiple() {
    let size: usize = kani::any();
    let alignment: usize = kani::any();
    let rounded = os::round(size, alignment);
    if !alignment.is_power_of_two() {
        assert_eq!(rounded, None);
        return;
    }

    let remainder_mask = alignment - 1;
    match rounded {
        Some(rounded) => {
            assert_eq!(rounded & remainder_mask, 0);
            assert!(rounded >= size);
            assert!(rounded - size < alignment);
        }
        None => {
            assert!(size > (usize::MAX & !remainder_mask));
        }
    }
}

#[kani::proof]
fn page_rounding_preserves_the_requested_extent() {
    let size: usize = kani::any();
    let largest_page_multiple = usize::MAX - (os::PAGE - 1);

    match os::page(size) {
        Some(rounded) => {
            assert_eq!(rounded % os::PAGE, 0);
            assert!(rounded >= size);
            assert!(rounded - size < os::PAGE);
        }
        None => {
            assert!(size > largest_page_multiple);
        }
    }
}

#[kani::proof]
fn aligned_class_is_the_first_with_enough_aligned_space() {
    let request: usize = kani::any();
    let alignment: usize = kani::any();
    kani::assume(alignment <= os::PAGE);
    let class = geometry::aligned_class(request, alignment);
    let Some(minimum) = os::round(request, alignment).map(|n| n.max(alignment)) else {
        assert_eq!(class, None);
        return;
    };

    if minimum > config::MAX_SMALL {
        assert_eq!(class, None);
    } else {
        let class = class.expect("a supported aligned request has a class");
        assert!((1..geometry::CLASSES).contains(&class));
        assert!(geometry::SIZES[class] >= minimum);
        assert!(geometry::SIZES[class - 1] < minimum);
        assert_eq!(geometry::SIZES[class] & (alignment - 1), 0);
    }
}

#[kani::proof]
fn large_size_rounds_up_to_the_first_supported_extent() {
    let request: usize = kani::any();
    let minimum = request.max(os::PAGE);

    match geometry::large_size(request) {
        Some(rounded) => {
            assert!(rounded <= isize::MAX.cast_unsigned());
            assert!(rounded >= minimum);
            let step = if config::LARGE_SIZE_CLASSES {
                minimum.next_power_of_two() / 8
            } else {
                os::PAGE
            };
            assert_eq!(rounded & (step - 1), 0);
            assert!(rounded - minimum < step);
        }
        None => {
            // The power-of-two boundary itself would exceed isize::MAX.
            let step = if config::LARGE_SIZE_CLASSES {
                1 << (usize::BITS - 4)
            } else {
                os::PAGE
            };
            assert!(minimum > (usize::MAX / 2) & !(step - 1));
        }
    }
}

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

static REJECT_COPY: AtomicBool = AtomicBool::new(false);

fn stop_rejected_copy(_: &str) -> ! {
    assert!(REJECT_COPY.load(Relaxed));
    // The actual fatal path aborts. Keep the assertion above and end this
    // modeled execution at the same point.
    kani::assume(false);
    unreachable!()
}

#[kani::proof]
#[kani::stub(os::fatal, stop_rejected_copy)]
fn copy_arithmetic_accepts_exactly_representable_disjoint_ranges() {
    let source: usize = kani::any();
    let destination: usize = kani::any();
    let size: usize = kani::any();
    let valid = source != 0
        && destination != 0
        && size <= usize::MAX / 2
        && source.max(destination) <= usize::MAX - size
        && source.abs_diff(destination) >= size;
    REJECT_COPY.store(!valid, Relaxed);

    os::check_copy(source, destination, size);
    assert!(valid);
}
