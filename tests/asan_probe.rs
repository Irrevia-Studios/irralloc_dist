//! Known-failure controls for the host sanitizer runtime.

use std::hint::black_box;

fn main() {
    match std::env::args().nth(1).as_deref() {
        None => heap_overread(),
        Some("use-after-free") => heap_use_after_free(),
        Some("leak") => leak(),
        Some(mode) => panic!("unknown sanitizer control: {mode}"),
    }
}

fn heap_overread() {
    let storage = Box::new([0u8; 32]);
    let offset = black_box(storage.len());
    // Deliberately read past the host allocation to exercise the sanitizer.
    unsafe {
        black_box(storage.as_ptr().wrapping_add(offset).read_volatile());
    }
}

fn heap_use_after_free() {
    let storage = Box::new(7u8);
    let address = black_box(Box::into_raw(storage));
    // SAFETY: this is the unique pointer returned by Box::into_raw.
    unsafe { drop(Box::from_raw(address)) };
    // Deliberate stale read of isolated host storage. ASan must stop the probe.
    unsafe { black_box(address.read_volatile()) };
}

#[inline(never)]
fn leak() {
    // Leave an unreachable host allocation for LeakSanitizer at process exit.
    let _ = black_box(Box::into_raw(Box::new([0u8; 37])));
}
