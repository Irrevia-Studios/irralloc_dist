#![allow(
    clippy::blanket_clippy_restriction_lints,
    clippy::implicit_return,
    clippy::question_mark_used,
    reason = "Maximum lint coverage retains idiomatic expression/Result control flow."
)]
#![forbid(unsafe_code)]
use core::{error::Error, fmt::Write as _};
use std::{env, fs, path::PathBuf};
fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rustc-check-cfg=cfg(irralloc_version_fixture)");
    let defaults = [
        ("N_ARENA", "4"),
        ("CLASS_REGION_SIZE", "34359738368"),
        ("EXTENDED_SIZE_CLASSES", "true"),
        ("LARGE_SIZE_CLASSES", "true"),
        ("ZERO_ON_FREE", "true"),
        ("ZERO_ON_ALLOC", "false"),
        ("WARNINGS_ARE_ERRORS", "false"),
        ("TOLERATE_REFCOUNT_TYPE_MISMATCH", "false"),
        ("WRITE_AFTER_FREE_CHECK", "true"),
        ("SLOT_RANDOMIZE", "true"),
        ("SLAB_CANARY", "true"),
        ("CANARY_CACHE", "true"),
        ("ADJACENT_CANARY_ALWAYS", "false"),
        ("ADJACENT_CANARY_SAMPLE_RATE", "10000"),
        ("TRUSTED_CANARY_SAMPLE_RATE", "10000"),
        ("CANARY_BACKEND", "siphash"),
        ("SLAB_QUARANTINE_RANDOM_LENGTH", "1"),
        ("SLAB_QUARANTINE_QUEUE_LENGTH", "1"),
        ("SLAB_QUARANTINE_MIN_LENGTH", "16"),
        ("FREE_SLABS_MIN_REUSE_DELAY", "16"),
        ("SLAB_SELECTION_WINDOW", "8"),
        ("GUARD_SLABS_INTERVAL", "1"),
        ("GUARD_SIZE_DIVISOR", "2"),
        ("REGION_QUARANTINE_RANDOM_LENGTH", "256"),
        ("REGION_QUARANTINE_QUEUE_LENGTH", "1024"),
        ("REGION_QUARANTINE_SKIP_THRESHOLD", "33554432"),
        ("FREE_SLABS_QUARANTINE_RANDOM_LENGTH", "32"),
        ("STATS", "false"),
        ("SELF_INIT", "true"),
        ("SEAL_METADATA", "true"),
        ("ENFORCE_METADATA", "false"),
        ("GVISOR_COMPAT", "true"),
        ("KERNEL_GUARDS", "true"),
        ("LABEL_MEMORY", "false"),
        ("ISOLATED_TYPES_MAX", "16"),
        ("ISOLATED_REGION_SIZE", "2097152"),
        ("ISOLATED_VA_BUDGET", "67108864"),
        ("GUARDED_SAMPLE_RATE", "10000"),
        ("GUARDED_SLOTS", "128"),
        ("GUARDED_QUARANTINE_LENGTH", "64"),
        ("TYPE_METADATA_REGION_SIZE", "34359738368"),
    ];
    let mut text = String::new();
    for (name, default) in defaults {
        let key = format!("CONFIG_{name}");
        println!("cargo:rerun-if-env-changed={key}");
        let mut value = env::var(&key).unwrap_or_else(|_| default.to_owned());
        if name == "CANARY_BACKEND" {
            if !matches!(value.as_str(), "siphash" | "chacha" | "xor") {
                return Err(format!("{key} must be siphash/chacha/xor").into());
            }
            println!(
                "cargo:rustc-check-cfg=cfg(canary_backend, values(\"siphash\", \"chacha\", \"xor\"))"
            );
            println!("cargo:rustc-cfg=canary_backend=\"{value}\"");
            continue;
        }
        let boolean = matches!(default, "true" | "false");
        if boolean {
            if !matches!(value.as_str(), "true" | "false") {
                return Err(format!("{key} must be true/false").into());
            }
        } else {
            let number: usize = value
                .parse()
                .map_err(|error| format!("{key} must be an unsigned integer: {error}"))?;
            let digits = number.to_string();
            value.clear();
            let mut remaining = digits.len();
            for (i, digit) in digits.chars().enumerate() {
                if i != 0 && remaining.is_multiple_of(3) {
                    value.push('_');
                }
                value.push(digit);
                remaining = remaining.saturating_sub(1);
            }
        }
        writeln!(
            text,
            "pub const {name}: {} = {value};",
            if boolean { "bool" } else { "usize" }
        )?;
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").ok_or("Cargo did not supply OUT_DIR")?)
            .join("config.rs"),
        text,
    )?;
    Ok(())
}
