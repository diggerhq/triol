//! Replays vectors/*.tsv, written by the independent model vectors/model.py.

use tirol_pasteboard::drag::{accept, restrict};
use tirol_pasteboard::pasteboard::{split_wire_type, wire_type};
use tirol_pasteboard::uti::conforms_to;

fn rows(name: &str) -> Vec<Vec<String>> {
    let p = format!("{}/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(p).unwrap();
    let rows: Vec<Vec<String>> = text
        .lines()
        .skip(1)
        .map(|l| l.split('\t').map(str::to_string).collect())
        .collect();
    assert!(!rows.is_empty(), "{name} is empty");
    rows
}

#[test]
fn drag_operations_match_the_model() {
    let rows = rows("ops.tsv");
    for r in &rows {
        let n: Vec<u64> = r.iter().map(|x| x.parse().unwrap()).collect();
        let narrowed = restrict(n[0] as u32, n[1]);
        assert_eq!(narrowed as u64, n[3], "narrowed {r:?}");
        assert_eq!(accept(n[2] as u32, narrowed) as u64, n[4], "final {r:?}");
    }
    assert_eq!(rows.len(), 252);
}

#[test]
fn conformance_matches_the_model() {
    let rows = rows("uti.tsv");
    for r in &rows {
        assert_eq!(conforms_to(&r[0], &r[1]), r[2] == "1", "{r:?}");
    }
    assert_eq!(rows.len(), 361);
}

#[test]
fn item_encoding_matches_the_model() {
    for r in rows("wire.tsv") {
        match r[0].as_str() {
            "enc" => assert_eq!(wire_type(r[1].parse().unwrap(), &r[2]), r[3], "{r:?}"),
            "dec" => {
                let want = (r[2] != "-").then(|| (r[2].parse::<usize>().unwrap(), r[3].as_str()));
                assert_eq!(split_wire_type(&r[1]), want, "{r:?}");
            }
            _ => panic!("{r:?}"),
        }
    }
}
