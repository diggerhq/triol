fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    println!("cargo:rerun-if-env-changed=TIROL_PAYLOADS");
    if std::env::var("TARGET").as_deref() != Ok("aarch64-unknown-none-softfloat") {
        return;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bin=tirol-launch-qemu=-T{dir}/link.ld");
    println!("cargo:rustc-link-arg-bin=tirol-launch-qemu=--build-id=none");
    // Payload bytes are embedded as data; check.sh builds them (qemu/payloads/build.sh).
    let p = std::env::var("TIROL_PAYLOADS").expect("TIROL_PAYLOADS: directory of built payloads");
    for name in ["success", "tsd"] {
        let f = format!("{p}/{name}.macho");
        assert!(std::path::Path::new(&f).is_file(), "missing payload {f}");
        println!("cargo:rerun-if-changed={f}");
        println!("cargo:rustc-env=TIROL_PAYLOAD_{}={f}", name.to_uppercase());
    }
}
