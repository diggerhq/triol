fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=tirol-r02-qemu=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-r02-qemu=--build-id=none");
    }
}
