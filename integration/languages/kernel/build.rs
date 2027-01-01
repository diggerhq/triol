fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    println!("cargo:rerun-if-env-changed=TIROL_F085_FIXTURES");
    if std::env::var("TARGET").as_deref() != Ok("aarch64-unknown-none-softfloat") {
        return;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bin=tirol-languages=-T{dir}/link.ld");
    println!("cargo:rustc-link-arg-bin=tirol-languages=--build-id=none");
    // Guest images are embedded as data; ../check.sh builds and hash-checks them.
    let p = std::env::var("TIROL_F085_FIXTURES")
        .expect("TIROL_F085_FIXTURES: directory of built fixtures");
    for (var, name) in [
        ("GOFMT", "gofmt.darwin-arm64"),
        ("LIBSYSTEM", "libSystem.B.dylib"),
        ("LIBRESOLV", "libresolv.9.dylib"),
        ("DYLD", "dyld"),
        ("CASE_OK", "ok.go"),
        ("CASE_BAD", "bad.go"),
    ] {
        let f = format!("{p}/{name}");
        assert!(std::path::Path::new(&f).is_file(), "missing fixture {f}");
        println!("cargo:rerun-if-changed={f}");
        println!("cargo:rustc-env=TIROL_F085_{var}={f}");
    }
}
