fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    println!("cargo:rerun-if-env-changed=TIROL_C06_FIXTURES");
    if std::env::var("TARGET").as_deref() != Ok("aarch64-unknown-none-softfloat") {
        return;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bin=tirol-dynamic=-T{dir}/link.ld");
    println!("cargo:rustc-link-arg-bin=tirol-dynamic=--build-id=none");
    // Guest images are embedded as data; check.sh builds them (fixtures/build.sh).
    let p = std::env::var("TIROL_C06_FIXTURES")
        .expect("TIROL_C06_FIXTURES: directory of built fixtures");
    for (var, name) in [
        ("PROG", "c06prog"),
        ("LIBSYSTEM", "libSystem.B.dylib"),
        ("LIBC06", "libc06.dylib"),
        ("LIBC06_NOINIT", "libc06-noinit.dylib"),
        ("LIBC06_BADFIXUP", "libc06-badfixup.dylib"),
        ("DYLD", "dyld"),
    ] {
        let f = format!("{p}/{name}");
        assert!(std::path::Path::new(&f).is_file(), "missing fixture {f}");
        println!("cargo:rerun-if-changed={f}");
        println!("cargo:rustc-env=TIROL_C06_{var}={f}");
    }
}
