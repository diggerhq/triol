//! Embeds the launch table written by ../tools/run.py (DYLD_EXEC_CASES: a Rust file of
//! blobs and cases). Host builds get an empty table.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    println!("cargo:rerun-if-env-changed=DYLD_EXEC_CASES");
    let out = env::var("OUT_DIR").unwrap();
    let dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let target = env::var("TARGET").unwrap_or_default();
    let dst = Path::new(&out).join("cases.rs");
    match env::var("DYLD_EXEC_CASES") {
        Ok(src) => {
            println!("cargo:rerun-if-changed={src}");
            fs::write(&dst, format!("include!(\"{src}\");\n")).unwrap();
        }
        Err(_) => {
            assert!(
                target != "aarch64-unknown-none-softfloat",
                "set DYLD_EXEC_CASES (tools/run.py writes it)"
            );
            fs::write(
                &dst,
                "const BLOBS: &[&[u8]] = &[]; const CASES: &[Case] = &[];\n",
            )
            .unwrap();
        }
    }
    if target == "aarch64-unknown-none-softfloat" {
        println!("cargo:rustc-link-arg-bin=tirol-dyld-exec=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-dyld-exec=--build-id=none");
    }
}
