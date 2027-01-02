// Adapted from drivers/virtio/build.rs (F09): the link script applies to the guest only.
// It also generates the NFD table from the host Python's `unicodedata` (tools/gen_nfd.py).
fn main() {
    println!("cargo:rerun-if-changed=tools/gen_nfd.py");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("nfd_table.rs");
    let python = std::env::var("PYTHON3").unwrap_or_else(|_| "python3".into());
    let ok = std::process::Command::new(&python)
        .args(["-I", "tools/gen_nfd.py"])
        .arg(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(
        ok,
        "{python} -I tools/gen_nfd.py failed: python3 is needed to build"
    );
    println!("cargo:rerun-if-env-changed=PYTHON3");
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=tirol-vfs-darwin=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-vfs-darwin=--build-id=none");
    }
}
