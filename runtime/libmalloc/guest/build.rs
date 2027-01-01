//! Embeds the EL0 image named by L07_GUEST_DIR (guest.bin, guest.layout) and the
//! unsupported-entry table generated from ../src/unsupported.list.
use std::{env, fs, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=src/entry.S");
    println!("cargo:rerun-if-env-changed=L07_GUEST_DIR");
    let out = env::var("OUT_DIR").unwrap();
    let dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let target = env::var("TARGET").unwrap_or_default();
    let img = Path::new(&out).join("image.rs");
    let Ok(guest) = env::var("L07_GUEST_DIR") else {
        // Host builds (no image): an empty launch list keeps the crate compiling.
        fs::write(&img, "#[allow(dead_code)] const IMAGE: &[u8] = &[]; #[allow(dead_code)] const IMAGE_BASE: u64 = 0; #[allow(dead_code)] const IMAGE_DATA_OFF: u64 = 0; #[allow(dead_code)] const IMAGE_MEM: u64 = 0; #[allow(dead_code)] const IMAGE_ENTRY: u64 = 0; #[allow(dead_code)] const LAUNCHES: u32 = 0; #[allow(dead_code)] const UNSUPPORTED: &[(u64, &str)] = &[];\n").unwrap();
        if target == "aarch64-unknown-none-softfloat" {
            panic!("set L07_GUEST_DIR to the output of tools/build_guest.sh");
        }
        return;
    };
    println!("cargo:rerun-if-changed={guest}/guest.bin");
    println!("cargo:rerun-if-changed={guest}/guest.layout");
    println!("cargo:rerun-if-changed={dir}/../src/unsupported.list");
    let layout = fs::read_to_string(format!("{guest}/guest.layout")).unwrap();
    let field = |k: &str| -> String {
        layout
            .split_whitespace()
            .find_map(|kv| kv.strip_prefix(&format!("{k}=")).map(str::to_string))
            .unwrap_or_else(|| panic!("layout field {k}"))
    };
    let table = Path::new(&out).join("unsupported.rs");
    let ok = Command::new("python3")
        .args(["-I", &format!("{dir}/../tools/gen_unsupported.py")])
        .arg(format!("{dir}/../src/unsupported.list"))
        .arg("--rust")
        .arg(&table)
        .status()
        .unwrap()
        .success();
    assert!(ok, "gen_unsupported.py");
    fs::write(
        &img,
        format!(
            "const IMAGE: &[u8] = include_bytes!(\"{guest}/guest.bin\");\n\
             const IMAGE_BASE: u64 = {};\nconst IMAGE_DATA_OFF: u64 = {};\n\
             const IMAGE_MEM: u64 = {};\nconst IMAGE_ENTRY: u64 = {};\n\
             /// Launches: 1 zones, 2 wrongzone, 3 unsupported, 4 doublefree.\n\
             const LAUNCHES: u32 = 4;\ninclude!(\"{}\");\n",
            field("base"),
            field("data_off"),
            field("mem_len"),
            field("entry"),
            table.display()
        ),
    )
    .unwrap();
    if target == "aarch64-unknown-none-softfloat" {
        println!("cargo:rustc-link-arg-bin=tirol-libmalloc-guest=-T{dir}/link.ld");
        println!("cargo:rustc-link-arg-bin=tirol-libmalloc-guest=--build-id=none");
    }
}
