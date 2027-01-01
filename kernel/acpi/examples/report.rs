//! Host report over an `acpidump` text capture (QEMU vector or Azure VM):
//! `cargo run --features std --example report -- <dump.txt>`
//! Prints the same `TIROL ACPI` lines the guest prints (no device probes);
//! exits 1 with `TIROL ACPI FAIL ...` when discovery refuses the tables.
use std::process::exit;
use tirol_acpi::{acpidump::Dump, discover, report};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: report <acpidump.txt>");
        exit(2)
    });
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        exit(2)
    });
    let dump = Dump::parse(&text).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        exit(2)
    });
    let Some(rsdp) = dump.rsdp() else {
        eprintln!("{path}: no RSDP in the dump");
        exit(2)
    };
    let mut out = String::new();
    match discover(&dump, rsdp, &[]) {
        Ok(p) => {
            report::write(&mut out, &p).unwrap();
            print!("{out}");
        }
        Err(e) => {
            report::fail(&mut out, &e).unwrap();
            print!("{out}");
            exit(1)
        }
    }
}
