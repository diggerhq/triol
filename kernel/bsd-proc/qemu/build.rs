fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/fixture.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        println!("cargo:rustc-link-arg-bin=tirol-bsd-proc-qemu=-Tlink.ld");
        println!("cargo:rustc-link-arg-bin=tirol-bsd-proc-qemu=--build-id=none");
    }
}
