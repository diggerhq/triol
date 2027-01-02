// SPDX-License-Identifier: Apache-2.0
//! Emit unsigned candidate inventory bytes, never a signature.
#![forbid(unsafe_code)]
use std::{
    fs::File,
    io::{Read, Write},
};
use tirol_start::{GuestStore, Kind};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut build = [0; 32];
    let record = args.next().ok_or("expected build record SHA-256")?;
    if record.len() != 64 || !record.is_ascii() {
        return Err("invalid build record SHA-256".into());
    }
    for (i, byte) in build.iter_mut().enumerate() {
        let pair = &record[2 * i..2 * i + 2];
        if !pair.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid hex".into());
        }
        *byte = u8::from_str_radix(pair, 16).map_err(|_| "invalid hex")?;
    }
    let mut store = GuestStore::cpu_with_signed_interpreter();
    for pair in args {
        let (path, file) = pair.split_once('=').ok_or("expected PATH=FILE")?;
        let kind = if path == "/usr/lib/dyld" {
            Kind::Interpreter
        } else {
            Kind::Dylib
        };
        let mut bytes = Vec::new();
        File::open(file)
            .and_then(|f| {
                f.take(tirol_start::store::CPU_STORE_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|e| format!("{path}: {e}"))?;
        store.add(path, kind, bytes).map_err(|e| format!("{e:?}"))?;
    }
    let data = tirol_system_inventory::inventory(&store, &build).map_err(|e| format!("{e:?}"))?;
    std::io::stdout()
        .lock()
        .write_all(&data)
        .map_err(|e| e.to_string())
}
