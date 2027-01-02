//! Check a captured property blob: decode it (binary if it starts with d3/d4, XML
//! otherwise), print its typed form, re-encode it and report whether the bytes match.
//!
//!     cargo run --example roundtrip -- capture.bin
//!
//! Exit status: 0 exact round trip, 1 decoded but bytes differ, 2 refused.
use std::process::exit;
use tirol_iokit_serialize::*;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: roundtrip <blob>");
        exit(2)
    });
    let input = std::fs::read(&path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        exit(2)
    });
    let mut nodes = vec![Node::EMPTY; 1 << 20];
    let mut heap = vec![0u8; input.len().max(64) * 2];
    let mut doc = Doc::new(&mut nodes, &mut heap);
    let lim = Limits {
        max_input: 64 << 20,
        max_objects: 1 << 20,
        ..Limits::DEFAULT
    };
    let is_binary = matches!(input.first(), Some(0xd3 | 0xd4));
    let r = if is_binary {
        binary::decode(&input, &lim, &mut doc)
    } else {
        xml::decode(&input, &lim, &mut doc)
    };
    if let Err(e) = r {
        println!("refused: {e:?} (IOReturn 0x{:08x})", e.io_return());
        exit(2);
    }
    let mut out = vec![0u8; input.len() * 4 + 1024];
    let n = typed(&doc, &mut out).expect("typed");
    println!("typed: {}", String::from_utf8_lossy(&out[..n]));
    let n = if is_binary {
        binary::encode(&doc, &mut out)
    } else {
        xml::encode(&doc, &mut out)
    }
    .expect("encode");
    match out[..n].iter().zip(&input).position(|(a, b)| a != b) {
        None if n == input.len() => println!("exact: {n} bytes"),
        p => {
            println!(
                "differs at offset {} (re-encoded {n} bytes, input {})",
                p.unwrap_or(n.min(input.len())),
                input.len()
            );
            exit(1);
        }
    }
}
