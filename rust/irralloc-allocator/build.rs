//! Select an existing native library; the allocator is never rebuilt here.
#![allow(
    clippy::blanket_clippy_restriction_lints,
    clippy::implicit_return,
    clippy::question_mark_used,
    clippy::print_stdout,
    reason = "Cargo build scripts report directives on stdout and use Result propagation."
)]
#![forbid(unsafe_code)]
use core::error::Error;
use std::{env, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-env-changed=IRRALLOC_LIB_DIR");
    if let Some(selected) = env::var_os("IRRALLOC_LIB_DIR") {
        let directory = PathBuf::from(selected).canonicalize()?;
        if !directory.join("libirralloc.so").is_file() {
            return Err("IRRALLOC_LIB_DIR must contain a completed libirralloc.so".into());
        }
        println!("cargo:rustc-link-search=native={}", directory.display());
    }
    Ok(())
}
