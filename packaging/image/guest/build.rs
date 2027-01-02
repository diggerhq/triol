fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    println!("cargo:rerun-if-env-changed=TIROL_IMAGE_ROOT");
    println!("cargo:rerun-if-env-changed=TIROL_IMAGE_VERSION");
    // The manifest root is the trust anchor: the guest refuses an image whose manifest
    // hashes to anything else. Host builds (tests, clippy) get a fixed placeholder.
    let root = std::env::var("TIROL_IMAGE_ROOT").unwrap_or_else(|_| "0".repeat(64));
    assert!(
        root.len() == 64
            && root
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
        "TIROL_IMAGE_ROOT must be 64 lower-case hex characters"
    );
    let ver = std::env::var("TIROL_IMAGE_VERSION").unwrap_or_else(|_| "0.0.0".into());
    assert!(
        ver.len() <= 16 && ver.bytes().all(|c| c.is_ascii_digit() || c == b'.'),
        "bad version"
    );
    println!("cargo:rustc-env=TIROL_IMAGE_ROOT={root}");
    println!("cargo:rustc-env=TIROL_IMAGE_VERSION={ver}");
    if std::env::var("TARGET").as_deref() == Ok("aarch64-unknown-none-softfloat") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bin=tirol-sysboot=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-sysboot=--build-id=none");
    }
}
