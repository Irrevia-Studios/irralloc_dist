#[allow(dead_code)]
#[path = "../src/random.rs"]
mod random;
mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}")
    }
    pub static SEEDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    pub fn seed(out: &mut [u8]) {
        let sequence = SEEDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        for (i, value) in out.iter_mut().enumerate() {
            *value = (sequence * 19 + i * 7) as u8;
        }
    }
}
fn output(partition: usize) -> (Vec<u8>, usize) {
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();
    let mut out = vec![0u8; 600_123];
    for chunk in out.chunks_mut(partition) {
        rng.bytes(chunk);
    }
    (out, os::SEEDS.load(std::sync::atomic::Ordering::Relaxed))
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("uninitialized") {
        random::Random::empty().bytes(&mut [0u8; 1]);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("uninitialized-word") {
        random::Random::empty().u64();
        return;
    }
    let whole = output(600_123);
    assert_eq!(whole.1, 3);
    assert_eq!(whole, output(1));
    assert_eq!(whole, output(257));
    // Compare fixed-size draws with the original byte interface at every
    // cache offset, including mixed unaligned reads and reseed crossings.
    for offset in (0..4096).chain(256 * 1024 - 8..=256 * 1024) {
        assert_eq!(word_trace(offset, false), word_trace(offset, true));
    }
    for offset in (0..4096).chain(256 * 1024 - 4..=256 * 1024) {
        assert_eq!(narrow_trace(offset, false), narrow_trace(offset, true));
    }
    assert_eq!(uniform_trace(false), uniform_trace(true));
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut singleton = random::Random::empty();
    singleton.initialize();
    assert_eq!(singleton.uniform(0), 0);
    assert_eq!(singleton.uniform(1), 0);
    let untouched = singleton.u64();
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    singleton.initialize();
    assert_eq!(untouched, singleton.u64());
    let mut rng = random::Random::empty();
    rng.initialize();
    for bound in [1usize, 2, 65_536, 65_537, 131_072, 536_870_912, usize::MAX] {
        let mut bins = 0u8;
        for _ in 0..10_000 {
            let value = rng.uniform(bound);
            assert!(value < bound);
            let bucket = ((value as u128 * 8) / bound as u128) as u32;
            bins |= 1u8 << bucket;
        }
        if bound >= 8 {
            assert_eq!(bins, 255);
        }
    }
    assert_eq!(rng.uniform(0), 0);

    // Reseeding happens on the first byte beyond the limit, even when that
    // byte is requested separately. Empty output must not advance the stream.
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();
    rng.bytes(&mut vec![0u8; 256 * 1024 - 1]);
    assert_eq!(os::SEEDS.load(std::sync::atomic::Ordering::Relaxed), 1);
    rng.bytes(&mut []);
    rng.bytes(&mut [0u8; 1]);
    rng.bytes(&mut []);
    assert_eq!(os::SEEDS.load(std::sync::atomic::Ordering::Relaxed), 1);
    rng.bytes(&mut [0u8; 1]);
    assert_eq!(os::SEEDS.load(std::sync::atomic::Ordering::Relaxed), 2);

    // Emit derived streams and the parent's post-derive stream for comparison
    // with the independent Python oracle. Derivation must not request entropy.
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut source = random::Random::empty();
    source.initialize();
    let mut child = random::Random::empty();
    child.derive(&mut source);
    let mut output = [0u8; 256];
    child.bytes(&mut output);
    print_hex(&output);
    let mut sibling = random::Random::empty();
    sibling.derive(&mut source);
    sibling.bytes(&mut output);
    print_hex(&output);
    source.bytes(&mut output);
    print_hex(&output);
    assert_eq!(os::SEEDS.load(std::sync::atomic::Ordering::Relaxed), 1);
}

fn word_trace(offset: usize, byte_interface: bool) -> (Vec<u8>, usize) {
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();
    let mut prefix = vec![0u8; offset];
    rng.bytes(&mut prefix);
    let mut output = Vec::new();
    for i in 0..128 {
        let mut word = [0u8; 8];
        if byte_interface {
            rng.bytes(&mut word);
        } else {
            word = rng.u64().to_ne_bytes();
        }
        output.extend_from_slice(&word);
        let mut tail = vec![0u8; i % 17];
        rng.bytes(&mut tail);
        output.extend_from_slice(&tail);
    }
    (output, os::SEEDS.load(std::sync::atomic::Ordering::Relaxed))
}

fn uniform_trace(eager_threshold: bool) -> (Vec<usize>, usize) {
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();
    let mut bounds = vec![0usize, 1, 3, 7, 10_000, usize::MAX / 2 + 1, usize::MAX];
    for bit in 1..usize::BITS {
        let bound = 1usize << bit;
        bounds.extend([bound - 1, bound, bound + 1]);
    }
    let mut output = Vec::new();
    for _ in 0..256 {
        for &bound in &bounds {
            let value = if !eager_threshold {
                rng.uniform(bound)
            } else if bound <= 1 {
                0
            } else if let Ok(bound) = u32::try_from(bound) {
                let threshold = bound.wrapping_neg() % bound;
                loop {
                    // Independent byte-interface oracle for the narrow draw.
                    let mut bytes = [0u8; 4];
                    rng.bytes(&mut bytes);
                    let product = u64::from(u32::from_ne_bytes(bytes)) * u64::from(bound);
                    if product as u32 >= threshold {
                        break (product >> 32) as usize;
                    }
                }
            } else {
                let bound = bound as u64;
                let threshold = bound.wrapping_neg() % bound;
                loop {
                    let product = u128::from(rng.u64()) * u128::from(bound);
                    if product as u64 >= threshold {
                        break (product >> 64) as usize;
                    }
                }
            };
            output.push(value);
        }
    }
    // Compare subsequent words as well as outputs: rejection must consume the
    // same stream bytes and request entropy at the same reseed boundaries.
    for _ in 0..64 {
        output.push(rng.u64() as usize);
    }
    (output, os::SEEDS.load(std::sync::atomic::Ordering::Relaxed))
}

fn print_hex(bytes: &[u8]) {
    for byte in bytes {
        print!("{byte:02x}");
    }
    println!();
}

fn narrow_trace(offset: usize, byte_interface: bool) -> (Vec<u8>, usize) {
    os::SEEDS.store(0, std::sync::atomic::Ordering::Relaxed);
    let mut rng = random::Random::empty();
    rng.initialize();
    rng.bytes(&mut vec![0u8; offset]);
    let mut output = Vec::new();
    for i in 0..128 {
        let mut bytes = [0u8; 4];
        if byte_interface {
            rng.bytes(&mut bytes);
        } else {
            bytes = rng.u32().to_ne_bytes();
        }
        output.extend_from_slice(&bytes);
        // Mix narrow/nonce draws across every alignment and cache boundary.
        output.extend_from_slice(&rng.u64().to_ne_bytes());
        let mut tail = vec![0u8; i % 17];
        rng.bytes(&mut tail);
        output.extend_from_slice(&tail);
    }
    (output, os::SEEDS.load(std::sync::atomic::Ordering::Relaxed))
}
