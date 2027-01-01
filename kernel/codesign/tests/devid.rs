//! Developer-ID positive case and negative control on a real release binary: GitHub CLI
//! 2.108.0 macOS arm64 (MIT), fetched and sha256-checked by check.sh into `K08_DEVID`; never
//! committed (PROVENANCE.json record `k08-devid-gh-2.108.0-macos-arm64`). NOT RUN when unset.
use tirol_codesign::flags::*;
use tirol_codesign::{find_signature, CsProcess, Mode, PageVerdict, Signature, KILL_INVALID_PAGE};

const CDHASH: &str = "7272476faf9bd10419b8cdfaf8bc26ab4180dabf";
const SHA256: &str = "c4e10bba44aa5b8cc93233174b03479b85c9bb312c415d9757bac1dfbc51ad70";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn developer_id_release() {
    let Ok(path) = std::env::var("K08_DEVID") else {
        eprintln!("K08 Developer-ID sample: NOT RUN (K08_DEVID unset)");
        return;
    };
    let f = std::fs::read(path).unwrap();
    assert_eq!(
        hex(&tirol_codesign::sha::sha256(&f)),
        SHA256,
        "pinned input"
    );
    let sig = find_signature(&f)
        .and_then(|r| Signature::parse(&f, r))
        .unwrap();
    assert_eq!(hex(&sig.cd.cdhash()), CDHASH);
    assert_eq!(sig.cd.team_id, Some(&b"VEKTX9H2N7"[..]));
    assert!(sig.cms.is_some(), "Developer-ID carries a CMS blob");

    // Positive: loads in enforce, every page verifies, not ad-hoc, hardened runtime.
    let mut p = CsProcess::exec(1, 1, &f, Mode::Enforce).unwrap();
    let limit = sig.cd.code_limit as usize;
    for off in (0..limit).step_by(0x4000) {
        let end = (off + 0x4000).min(limit);
        assert_eq!(
            p.on_map(off as u64, &f[off..end], true),
            PageVerdict::Valid,
            "@{off:#x}"
        );
    }
    assert_ne!(p.flags() & CS_VALID, 0);
    assert_ne!(p.flags() & CS_RUNTIME, 0);
    assert_eq!(p.flags() & CS_ADHOC, 0, "Developer-ID is not ad-hoc");
    let exec_flags = p.flags();

    // Negative control: one flipped byte in a code page kills it in enforce.
    let mut g = f.clone();
    let off = 0x8000;
    g[off + 0x123] ^= 1;
    let mut p = CsProcess::exec(2, 1, &g, Mode::Enforce).unwrap();
    assert_eq!(
        p.on_map(off as u64, &g[off..off + 0x4000], true),
        PageVerdict::Kill(KILL_INVALID_PAGE)
    );
    assert_eq!(p.flags() & CS_VALID, 0);
    println!(
        "K08 devid: gh 2.108.0 ok cdhash={CDHASH} exec_flags={exec_flags:#010x} flip_flags={:#010x}",
        p.flags()
    );
}
