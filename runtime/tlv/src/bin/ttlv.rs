//! ttlv: print the L01 thread-local plan of one Mach-O image as v0 JSON.
//!
//! ttlv FILE              plan; exit 0 ok, 1 fail, 2 unsupported, 64 usage
//! ttlv FILE --blob OUT   also write the TLVB v0 registration blob for the guest harness
use std::process::exit;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (file, blob) = match a.as_slice() {
        [f] => (f, None),
        [f, b, o] if b == "--blob" => (f, Some(o)),
        _ => {
            eprintln!("usage: ttlv FILE [--blob OUT]");
            exit(64)
        }
    };
    let bytes = std::fs::read(file).unwrap_or_else(|e| {
        eprintln!("ttlv: {file}: {e}");
        exit(64)
    });
    let code = |e: &tirol_tlv::Error| match e.kind {
        tirol_tlv::Kind::Fail => 1,
        tirol_tlv::Kind::Unsupported => 2,
    };
    match tirol_tlv::plan(&bytes) {
        Ok(p) => {
            if let Some(out) = blob {
                match tirol_tlv::blob(&bytes, &p) {
                    Ok(b) => std::fs::write(out, b).unwrap_or_else(|e| {
                        eprintln!("ttlv: {out}: {e}");
                        exit(64)
                    }),
                    Err(e) => {
                        println!("{}", tirol_tlv::error_json(&e));
                        exit(code(&e))
                    }
                }
            }
            println!("{}", tirol_tlv::plan_json(&p));
        }
        Err(e) => {
            println!("{}", tirol_tlv::error_json(&e));
            exit(code(&e))
        }
    }
}
