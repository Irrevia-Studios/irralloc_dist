#![no_std]

pub fn read(value: &u8) -> u8 {
    // SAFETY: value is a live shared byte. The fixture must still fail when the
    // dependency policy forbids unsafe code, regardless of this justification.
    unsafe { core::ptr::read_volatile(value) }
}
