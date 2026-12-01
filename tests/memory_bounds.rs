#[path = "../src/memory.rs"]
mod memory;
fn main() {
    let mut bytes = [0u8; 257];
    for length in 0..=bytes.len() {
        assert!(memory::all_zero(&bytes[..length]));
        for index in 0..length {
            bytes[index] = 1;
            assert!(!memory::all_zero(&bytes[..length]));
            bytes[index] = 0;
        }
        // Poison exactly beyond the view: word loads must not read its tail.
        if length < bytes.len() {
            bytes[length] = 1;
            assert!(memory::all_zero(&bytes[..length]));
            bytes[length] = 0;
        }
    }
    // Every alignment offset, with poisoned bytes on both sides of the view.
    // Grouped scans must inspect every in-range byte without reading padding.
    for offset in 0..32 {
        for length in 0..=257 {
            let mut storage = [0xffu8; 320];
            storage[offset..offset + length].fill(0);
            assert!(memory::all_zero(&storage[offset..offset + length]));
            for index in offset..offset + length {
                storage[index] = 0x80;
                assert!(!memory::all_zero(&storage[offset..offset + length]));
                storage[index] = 0;
            }
        }
    }
}
