//! Replays every `vectors/*.trace` and compares with its `.expected`.
//! `BLESS=1` rewrites the expected files (review the diff before committing).

use std::fs;
use std::path::Path;

#[test]
fn vectors_match_expected() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("vectors");
    let mut n = 0;
    let mut bad = Vec::new();
    let mut names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "trace"))
        .collect();
    names.sort();
    for p in names {
        let got = tirol_events::trace::run(&fs::read_to_string(&p).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let exp_path = p.with_extension("expected");
        if std::env::var_os("BLESS").is_some() {
            fs::write(&exp_path, &got).unwrap();
        }
        let Ok(exp) = fs::read_to_string(&exp_path) else {
            // Traces without an expected file (the model's own) are checked
            // by the model diff in check.sh.
            continue;
        };
        n += 1;
        if got != exp {
            bad.push(p.display().to_string());
        }
        assert!(
            !got.contains("check fail"),
            "{}: invariant failed",
            p.display()
        );
    }
    assert!(n >= 7, "expected at least 7 vectors, found {n}");
    assert!(bad.is_empty(), "vectors differ: {bad:?}");
}
