#[allow(dead_code)]
#[path = "../src/canary.rs"]
mod canary;
#[allow(dead_code)]
#[path = "../src/random.rs"]
mod random;
mod os {
    pub fn fatal(message: &str) -> ! {
        panic!("{message}")
    }
    pub fn seed(_: &mut [u8]) {
        panic!("fixture must not request entropy")
    }
}

fn decode(text: &str) -> Vec<u8> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        eprintln!("expected complete hexadecimal byte pairs");
        std::process::exit(2);
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn main() {
    use std::io::BufRead as _;
    if std::env::args().nth(1).as_deref() == Some("bench") {
        let key = std::array::from_fn(|i| u8::try_from(i).unwrap());
        for trial in 0..9 {
            let start = std::time::Instant::now();
            let mut output = 0;
            for i in 0..1_000_000u64 {
                let mut input = [0u8; 24];
                input[..8].copy_from_slice(
                    &std::hint::black_box(0x1234_5000_0000 + ((i & 65535) << 4)).to_le_bytes(),
                );
                input[8..16].copy_from_slice(&std::hint::black_box(0x1234u64).to_le_bytes());
                input[16..]
                    .copy_from_slice(&std::hint::black_box(0xa4b5_c6d7_e8f9_0123u64).to_le_bytes());
                output ^= canary::value(std::hint::black_box(&key), input);
            }
            std::hint::black_box(output);
            println!(
                "{{\"trial\":{trial},\"ns\":{}}}",
                start.elapsed().as_nanos() as f64 / 1_000_000.0
            );
        }
        return;
    }
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let (key, message) = line.split_once(' ').unwrap();
        let key: [u8; 16] = decode(key).try_into().unwrap();
        let message = decode(message);
        for offset in 0..8 {
            let mut unaligned = vec![0; offset];
            unaligned.extend_from_slice(&message);
            assert_eq!(
                irralloc_siphash::hash(&key, &unaligned[offset..]),
                irralloc_siphash::hash(&key, &message)
            );
        }
        println!("{:016x}", irralloc_siphash::hash(&key, &message));
    }
}
