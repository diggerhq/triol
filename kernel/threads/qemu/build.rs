fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=../stubs/vectors.S");
    println!("cargo:rerun-if-changed=src/worker.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=tirol-threads-qemu=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-threads-qemu=--build-id=none");
    }
}
