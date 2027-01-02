// Links with M01's harness linker script (0x40200000, MMU off); nothing there is modified.
fn main() {
    println!("cargo:rerun-if-changed=../../../drivers/virtio-gpu/link.ld");
    println!("cargo:rerun-if-changed=../../../drivers/virtio-gpu/src/entry.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=tirol-readback-guest=-T{dir}/../../../drivers/virtio-gpu/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-readback-guest=--build-id=none");
    }
}
