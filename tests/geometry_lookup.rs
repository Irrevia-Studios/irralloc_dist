#![forbid(unsafe_code)]
#[allow(dead_code)]
#[path = "../src/config.rs"]
mod config;
#[allow(dead_code)]
#[path = "../src/division.rs"]
mod division;
#[allow(
    dead_code,
    unused_imports,
    reason = "The lookup fixture imports the complete geometry module, including its unused cached-divider reexports."
)]
#[path = "../src/geometry.rs"]
mod geometry;
mod os {
    pub const PAGE: usize = 4096;
    pub fn fatal(message: &str) -> ! {
        panic!("{message}")
    }
    pub fn round(n: usize, alignment: usize) -> Option<usize> {
        if !alignment.is_power_of_two() {
            return None;
        }
        n.checked_add(alignment.checked_sub(1)?)
            .map(|value| value & !(alignment - 1))
    }
    pub fn page(n: usize) -> Option<usize> {
        round(n, PAGE)
    }
}
fn main() {
    for n in 0..=geometry::MAX_SMALL + 4096 {
        if let Some(adjusted) = geometry::adjusted(n) {
            for alignment in [16, 32, 64, 128, 256, 512, 1024, 2048, 4096] {
                let class = if alignment == 16 {
                    geometry::small_class(adjusted)
                } else {
                    geometry::aligned_class(adjusted, alignment)
                };
                if let Some(class) = class {
                    let capacity = if class == 0 {
                        0
                    } else {
                        geometry::SIZES[class] - config::CANARY
                    };
                    assert!(capacity >= n);
                    assert!(u16::try_from(capacity - n).is_ok());
                }
            }
        }
        let expected = geometry::SIZES[..geometry::CLASSES]
            .iter()
            .position(|&size| size >= n);
        assert_eq!(geometry::small_class(n), expected, "size={n}");
        for alignment in [32, 64, 128, 256, 512, 1024, 2048, 4096] {
            let rounded = os::round(n, alignment).unwrap().max(alignment);
            let expected = geometry::SIZES[..geometry::CLASSES]
                .iter()
                .position(|&size| size >= rounded);
            assert_eq!(geometry::aligned_class(n, alignment), expected);
        }
    }
    for n in [usize::MAX, usize::MAX - 15, usize::MAX / 2] {
        assert_eq!(geometry::small_class(n), None);
        assert_eq!(geometry::aligned_class(n, 4096), None);
    }
    println!("size-class lookup matches the independent table scan");
}
