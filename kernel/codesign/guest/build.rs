// Embeds the independently signed binaries packed by check.sh (K08_GUEST_BLOB); empty if unset.
fn main() {
    println!("cargo:rerun-if-env-changed=K08_GUEST_BLOB");
    println!("cargo:rerun-if-changed=link.ld");
    let out = std::env::var("OUT_DIR").unwrap();
    let data = match std::env::var("K08_GUEST_BLOB") {
        Ok(p) => {
            println!("cargo:rerun-if-changed={p}");
            std::fs::read(p).unwrap()
        }
        Err(_) => Vec::new(),
    };
    std::fs::write(format!("{out}/real.bin"), data).unwrap();
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bins=--build-id=none");
    }
}
