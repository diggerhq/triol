//! `cargo run --example inspect -- FILE [MODE]`: parse FILE's signature, check every page,
//! and print one JSON line (cdhash, CodeDirectory fields, csflags at exec, entitlement blob
//! sizes, first bad page). Used by check.sh against independently signed binaries.

use std::fmt::Write;
use tirol_codesign::{find_signature, CsProcess, Mode, Signature};

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).expect("read");
    let sig = match find_signature(&bytes).and_then(|r| Signature::parse(&bytes, r)) {
        Ok(s) => s,
        Err(e) => {
            println!("{{\"error\":\"{e:?}\"}}");
            std::process::exit(2);
        }
    };
    let cd = sig.cd;
    let p = CsProcess::exec(1, 1, &bytes, Mode::Record).expect("record mode never denies");
    let pages = match sig.verify_all_pages(&bytes) {
        Ok(()) => "null".to_string(),
        Err(i) => i.to_string(),
    };
    println!(
        "{{\"cdhash\":\"{}\",\"version\":\"0x{:x}\",\"cd_flags\":\"0x{:x}\",\"hash_type\":{},\"page_shift\":{},\"code_slots\":{},\"code_limit\":{},\"ident\":\"{}\",\"team_id\":{},\"exec_seg_flags\":\"0x{:x}\",\"csflags\":\"0x{:08x}\",\"xml_ent\":{},\"der_ent\":{},\"cms\":{},\"cds\":{},\"bad_page\":{}}}",
        hex(&cd.cdhash()),
        cd.version,
        cd.flags,
        cd.hash_type.raw(),
        cd.page_shift,
        cd.n_code_slots,
        cd.code_limit,
        String::from_utf8_lossy(cd.ident),
        cd.team_id.map(|t| format!("\"{}\"", String::from_utf8_lossy(t))).unwrap_or("null".into()),
        cd.exec_seg_flags,
        p.flags(),
        sig.entitlements.map(|b| b.bytes.len()).unwrap_or(0),
        sig.der_entitlements.map(|b| b.bytes.len()).unwrap_or(0),
        sig.cms.map(|c| c.len() as i64).unwrap_or(-1),
        sig.cds.iter().flatten().count(),
        pages
    );
}
