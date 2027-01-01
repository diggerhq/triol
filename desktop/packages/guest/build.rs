fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    println!("cargo:rerun-if-env-changed=TIROL_H03_FIXTURES");
    if std::env::var("TARGET").as_deref() != Ok("aarch64-unknown-none-softfloat") {
        return;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bin=tirol-h03-guest=-T{dir}/link.ld");
    println!("cargo:rustc-link-arg-bin=tirol-h03-guest=--build-id=none");
    // Images are embedded as data; check.sh builds them (fixtures/build.sh).
    let p = std::env::var("TIROL_H03_FIXTURES")
        .expect("TIROL_H03_FIXTURES: directory of built fixtures");
    let mut files = vec![
        ("LIBSYSTEM", "libSystem.B.dylib".to_string()),
        ("DYLD", "dyld".to_string()),
        ("HELLO", "Hello.dmg".to_string()),
        ("HELLO_HPLUS", "HelloHPlus.dmg".to_string()),
    ];
    for case in [
        "exec_parent",
        "exe_symlink",
        "compressed_chunk",
        "data_checksum",
        "plist_duplicate_key",
        "arm64e_only",
        "slice_overlap",
    ] {
        files.push((
            Box::leak(case.to_uppercase().into_boxed_str()),
            format!("cases/{case}.dmg"),
        ));
    }
    for (var, name) in files {
        let f = format!("{p}/{name}");
        assert!(std::path::Path::new(&f).is_file(), "missing fixture {f}");
        println!("cargo:rerun-if-changed={f}");
        println!("cargo:rustc-env=TIROL_H03_{var}={f}");
    }
}
