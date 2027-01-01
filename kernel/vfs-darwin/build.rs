// Adapted from drivers/virtio/build.rs (F09): the link script applies to the guest only.
fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=tirol-vfs-darwin=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-vfs-darwin=--build-id=none");
    }
}
