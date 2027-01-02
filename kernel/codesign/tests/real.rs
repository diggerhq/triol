//! Binaries signed by independent tools (ld64.lld, rcodesign, ldid), built by check.sh into
//! `K08_REAL_DIR` with `independent.jsonl` from tools/independent.py. Skipped (reported NOT
//! RUN) when the directory is not set.
use tirol_codesign::flags::*;
use tirol_codesign::{find_signature, CsProcess, Mode, PageVerdict, Signature, KILL_INVALID_PAGE};

fn field<'a>(line: &'a str, key: &str) -> &'a str {
    let k = format!("\"{key}\": ");
    let s = &line[line.find(&k).unwrap() + k.len()..];
    let e = s.find([',', '}']).unwrap();
    s[..e].trim_matches('"')
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn independently_signed() {
    let Ok(dir) = std::env::var("K08_REAL_DIR") else {
        eprintln!("K08 real binaries: NOT RUN (K08_REAL_DIR unset)");
        return;
    };
    let index = std::fs::read_to_string(format!("{dir}/independent.jsonl")).unwrap();
    let mut n = 0;
    for line in index.lines() {
        let name = field(line, "file");
        let f = std::fs::read(format!("{dir}/{name}")).unwrap();
        let sig = find_signature(&f)
            .and_then(|r| Signature::parse(&f, r))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(
            hex(&sig.cd.cdhash()),
            field(line, "cdhash"),
            "{name}: cdhash"
        );
        assert_eq!(
            sig.cd.hash_type.raw().to_string(),
            field(line, "hash_type"),
            "{name}"
        );
        assert_eq!(
            sig.cd.n_code_slots.to_string(),
            field(line, "code_slots"),
            "{name}"
        );
        assert_eq!(
            field(line, "pages_ok"),
            "true",
            "{name}: python says pages bad"
        );

        // Positive: loads and every page verifies in enforce mode.
        let mut p = CsProcess::exec(1, 1, &f, Mode::Enforce).unwrap();
        let limit = sig.cd.code_limit as usize;
        for off in (0..limit).step_by(0x4000) {
            let end = (off + 0x4000).min(limit);
            assert_eq!(
                p.on_map(off as u64, &f[off..end], true),
                PageVerdict::Valid,
                "{name} @{off:#x}"
            );
        }
        assert_ne!(p.flags() & CS_VALID, 0);
        assert!(sig.is_adhoc(), "{name}: ad-hoc");
        // macOS 27.2.1 capture: VALID|KILL|0x0200_0000|SIGNED on every signed binary, no CS_ADHOC.
        assert_eq!(p.flags() & CS_EXEC_DEFAULT, CS_EXEC_DEFAULT, "{name}");
        assert_eq!(p.flags() & CS_ADHOC, 0, "{name}");
        let exec_flags = p.flags();

        // Negative control: one flipped byte in the code kills it.
        let mut g = f.clone();
        g[0x4000 - 7] ^= 1;
        let mut p = CsProcess::exec(2, 1, &g, Mode::Enforce).unwrap();
        let v = (0..limit).step_by(0x4000).map(|off| {
            let end = (off + 0x4000).min(limit);
            p.on_map(off as u64, &g[off..end], true)
        });
        assert_eq!(
            v.last(),
            Some(PageVerdict::Kill(KILL_INVALID_PAGE)),
            "{name}"
        );
        println!(
            "K08 real: {name} ok cdhash={} exec_flags={exec_flags:#010x} flip_flags={:#010x}",
            hex(&sig.cd.cdhash()),
            p.flags()
        );
        n += 1;
    }
    assert!(n >= 1);
}
