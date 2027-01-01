//! Every `vectors/*.trace` replayed by the Rust runner must print exactly its
//! `.expected` file (the outputs the independent model also produces;
//! check.sh diffs the model separately).
#![cfg(feature = "std")]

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
        let input = fs::read_to_string(&p).unwrap();
        let want = fs::read_to_string(p.with_extension("expected"))
            .unwrap_or_else(|_| panic!("{} has no .expected", p.display()));
        let got = tirol_kevent_ext::trace::run(&input).unwrap_or_else(|e| format!("ERROR {e}"));
        if got != want {
            bad.push(p.file_name().unwrap().to_string_lossy().into_owned());
        }
        n += 1;
    }
    assert!(n >= 7, "only {n} vectors");
    assert!(bad.is_empty(), "vectors differ: {bad:?}");
}
