//! vectors/v0.json: deterministic fixtures (this crate's test signer) with their cdhash,
//! exec csflags per mode and the verdict after one flipped byte. Rewritten only with
//! TIROL_WRITE_VECTOR=1.
mod common;
use common::*;
use tirol_codesign::sha::{sha256, HashType};
use tirol_codesign::{CsProcess, Mode, PageVerdict};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn render() -> String {
    let cases: Vec<(&str, Spec)> = vec![
        ("adhoc-sha256", Spec::default()),
        (
            "adhoc-sha1-sha256",
            Spec {
                hashes: vec![HashType::Sha1, HashType::Sha256],
                ..Spec::default()
            },
        ),
        (
            "linker-signed",
            Spec {
                cd_flags: 0x20002,
                requirements: false,
                cms: None,
                pad: 176,
                ..Spec::default()
            },
        ),
        (
            "adhoc-entitlements-runtime",
            Spec {
                cd_flags: 0x10002,
                xml: Some(XML_ENT.as_bytes().to_vec()),
                der: Some(der_ent()),
                ..Spec::default()
            },
        ),
        (
            "cms-team",
            Spec {
                cd_flags: 0,
                team: Some("ABCDE12345"),
                cms: Some(vec![0x30, 0x80, 0, 0]),
                ..Spec::default()
            },
        ),
    ];
    let mut out = String::from("{\n \"v\": 0,\n \"cases\": [\n");
    for (i, (name, spec)) in cases.iter().enumerate() {
        let f = build(spec);
        let mut modes = Vec::new();
        for (m, mode) in [
            ("record", Mode::Record),
            ("warn", Mode::Warn),
            ("enforce", Mode::Enforce),
        ] {
            let p = CsProcess::exec(1, 1, &f, mode).unwrap();
            let mut g = f.clone();
            g[0x1000] ^= 1;
            let mut q = CsProcess::exec(1, 1, &g, mode).unwrap();
            let v = match q.on_map(0, &g[..0x4000], true) {
                PageVerdict::Valid => "valid".to_string(),
                PageVerdict::Tolerated => "tolerated".to_string(),
                PageVerdict::Kill(r) => format!("kill:{}:{}:{}", r.signal, r.namespace, r.code),
            };
            modes.push(format!(
                "\"{m}\": {{\"csflags\": \"0x{:08x}\", \"flip\": \"{v}\", \"flip_csflags\": \"0x{:08x}\"}}",
                p.flags(),
                q.flags()
            ));
        }
        out += &format!(
            "  {{\"name\": \"{name}\", \"file_sha256\": \"{}\", \"cdhash\": \"{}\", {}}}{}\n",
            hex(&sha256(&f)),
            hex(&CsProcess::exec(1, 1, &f, Mode::Record)
                .unwrap()
                .cdhash()
                .unwrap()),
            modes.join(", "),
            if i + 1 < cases.len() { "," } else { "" }
        );
    }
    out + " ]\n}\n"
}

#[test]
fn vector() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    let got = render();
    if std::env::var("TIROL_WRITE_VECTOR").is_ok() {
        std::fs::write(path, &got).unwrap();
    }
    assert_eq!(std::fs::read_to_string(path).unwrap(), got);
}
