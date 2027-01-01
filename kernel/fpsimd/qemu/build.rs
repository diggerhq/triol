//! Links the harness and builds the EL0 C program (user/) into a flat image
//! that src/main.rs embeds. Tools: $CLANG (clang), $OBJCOPY (llvm-objcopy).
use std::{env, path::PathBuf, process::Command};

fn run(cmd: &mut Command) {
    let st = cmd.status().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(st.success(), "{cmd:?} failed");
}

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    for f in ["link.ld", "user/main.c", "user/crt.S", "user/user.ld"] {
        println!("cargo:rerun-if-changed={f}");
    }
    println!("cargo:rerun-if-env-changed=CLANG");
    println!("cargo:rerun-if-env-changed=OBJCOPY");
    if env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        println!(
            "cargo:rustc-link-arg-bin=tirol-fpsimd-qemu=-T{}/link.ld",
            dir.display()
        );
        println!("cargo:rustc-link-arg-bin=tirol-fpsimd-qemu=--build-id=none");
    }
    let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
    let objcopy = env::var("OBJCOPY").unwrap_or_else(|_| "llvm-objcopy".into());
    let elf = out.join("user.elf");
    run(Command::new(&clang)
        .args([
            "--target=aarch64-none-elf",
            "-O2",
            "-ffreestanding",
            "-fno-builtin",
        ])
        .args([
            "-nostdlib",
            "-static",
            "-mstrict-align",
            "-fno-stack-protector",
        ])
        .args([
            "-fno-pic",
            "-fuse-ld=lld",
            "-Wl,--build-id=none",
            "-Wall",
            "-Werror",
        ])
        .arg(format!("-Wl,-T,{}", dir.join("user/user.ld").display()))
        .arg(dir.join("user/crt.S"))
        .arg(dir.join("user/main.c"))
        .arg("-o")
        .arg(&elf));
    run(Command::new(&objcopy)
        .args(["-O", "binary"])
        .arg(&elf)
        .arg(out.join("user.bin")));
}
