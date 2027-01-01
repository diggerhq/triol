fn main() {
    let link = format!("{}/../virtio/link.ld", env!("CARGO_MANIFEST_DIR"));
    println!("cargo:rerun-if-changed={link}");
    if std::env::var("TARGET").unwrap() == "aarch64-unknown-none-softfloat" {
        println!("cargo:rustc-link-arg-bin=tirol-ext2=-T{link}");
    }
}
