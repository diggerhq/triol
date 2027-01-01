fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    if std::env::var("TARGET").as_deref() != Ok("aarch64-unknown-none-softfloat") {
        return;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bin=tirol-threads-b05-qemu=-T{dir}/link.ld");
    println!("cargo:rustc-link-arg-bin=tirol-threads-b05-qemu=--build-id=none");
}
