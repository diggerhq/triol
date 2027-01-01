// Links the bare-metal harness with A01's own linker script (kernel/boot/link.ld).
fn main() {
    println!("cargo:rerun-if-changed=../boot/link.ld");
    println!("cargo:rerun-if-changed=../boot/src/entry.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=tirol-bootscreen=-T{dir}/../boot/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-bootscreen=--build-id=none");
    }
}
