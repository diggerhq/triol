fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed={dir}/../../../drivers/virtio/link.ld");
    println!("cargo:rerun-if-changed={dir}/../../../drivers/virtio/src/entry.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        println!(
            "cargo:rustc-link-arg-bin=tirol-x04-guest=-T{dir}/../../../drivers/virtio/link.ld"
        );
        println!("cargo:rustc-link-arg-bin=tirol-x04-guest=--build-id=none");
    }
}
