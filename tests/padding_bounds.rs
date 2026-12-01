#[path = "../src/memory.rs"]
mod memory;
#[path = "../src/padding.rs"]
mod padding;
mod os {
    pub fn ptr(address: usize) -> *mut u8 {
        std::ptr::with_exposed_provenance_mut(address)
    }
    pub fn fatal(message: &str) -> ! {
        panic!("{message}")
    }
}
mod types {
    pub unsafe fn padding_check_required(handle: usize) -> bool {
        handle == 0
    }
}
fn main() {
    // Use initialized, owned storage throughout. A nonzero tail is supplied as
    // checker input without any access outside the Rust array's allocation.
    for offset in 0..16 {
        for length in 0..=63 {
            let mut bytes = [0x5au8; 96];
            let extent = 7;
            bytes[offset + extent..offset + extent + length].fill(0);
            let base = bytes.as_mut_ptr().expose_provenance() + offset;
            // SAFETY: the whole initialized view belongs to this array. The
            // tail is disjoint from the first seven payload bytes and bounded
            // by the declared capacity. The fixture has no concurrent users.
            unsafe { padding::check(base, extent, extent + length, 0) };
            if length != 0 {
                bytes[offset + extent + length - 1] = 1;
                assert_eq!(bytes[offset + extent + length - 1], 1);
                // SAFETY: the initialized checker view remains within the same
                // owned array. This changes its value without changing validity.
                let result = std::panic::catch_unwind(|| unsafe {
                    padding::check(base, extent, extent + length, 0);
                });
                let error = result.expect_err("nonzero padding must fail");
                assert_eq!(
                    error.downcast_ref::<String>().map(String::as_str),
                    Some("allocation padding corrupted")
                );
                // SAFETY: the identical valid view is exempted by the stub's
                // explicit claim, exercising policy selection without a scan.
                unsafe { padding::check(base, extent, extent + length, 1) };
            }
        }
    }
}
