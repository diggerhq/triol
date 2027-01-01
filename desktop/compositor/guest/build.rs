// Links the guest harness with A01's own linker script (kernel/boot/link.ld),
// as V01 (kernel/bootscreen/build.rs) does.
fn main() {
    println!("cargo:rerun-if-changed=../../../kernel/boot/link.ld");
    println!("cargo:rerun-if-changed=../../../kernel/boot/src/entry.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!(
            "cargo:rustc-link-arg-bin=tirol-compositor-guest=-T{dir}/../../../kernel/boot/link.ld"
        );
        println!("cargo:rustc-link-arg-bin=tirol-compositor-guest=--build-id=none");
    }
}
