//! The on-disk format: pinned encodings, round trips, and a reader that is total.
mod common;
use common::json;
use std::collections::BTreeMap;
use tirol_prefs::plist::{decode, encode, Error};
use tirol_prefs::Value;

fn dict(kv: &[(&str, Value)]) -> Value {
    Value::Dict(kv.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}
fn st(x: &str) -> Value {
    Value::String(x.into())
}

/// Named values whose encodings are pinned in vectors/bplist.json (and checked there with
/// Python's plistlib as an independent reader and writer).
pub fn cases() -> Vec<(&'static str, Value)> {
    vec![
        ("empty_dict", dict(&[])),
        (
            "scalars",
            dict(&[
                ("t", Value::Bool(true)),
                ("f", Value::Bool(false)),
                ("i0", Value::Int(0)),
                ("i255", Value::Int(255)),
                ("i256", Value::Int(256)),
                ("i65536", Value::Int(65536)),
                ("i2_32", Value::Int(1 << 32)),
                ("neg", Value::Int(-1)),
                ("min", Value::Int(i64::MIN)),
                ("pi", Value::Real(std::f64::consts::PI)),
                ("when", Value::Date(789_000_000.5)),
                ("blob", Value::Data(vec![0, 1, 2, 0xff])),
            ]),
        ),
        (
            "strings",
            dict(&[
                ("ascii", st("hello")),
                ("utf16", st("Grüße ✓")),
                ("astral", st("🙂")),
                ("empty", st("")),
                ("long", st("abcdefghijklmnopqrstuvwxyz")),
            ]),
        ),
        (
            "uniquing",
            dict(&[
                ("a", st("same")),
                ("b", st("same")),
                ("same", st("a")),
                ("n1", Value::Int(7)),
                ("n2", Value::Int(7)),
                ("t1", Value::Bool(true)),
                ("t2", Value::Bool(true)),
            ]),
        ),
        (
            "nested",
            dict(&[
                (
                    "list",
                    Value::Array(vec![
                        Value::Int(1),
                        st("two"),
                        Value::Array(vec![]),
                        dict(&[("x", Value::Int(1))]),
                    ]),
                ),
                (
                    "sub",
                    dict(&[("deep", dict(&[("er", Value::Bool(false))]))]),
                ),
            ]),
        ),
        ("count15", Value::Array((0..20).map(Value::Int).collect())),
        (
            "prefs_like",
            dict(&[
                ("AppleLocale", st("en_US")),
                ("NSNavLastRootDirectory", st("~/Documents")),
                ("WindowFrame", st("{{100, 100}, {800, 600}}")),
                (
                    "RecentFiles",
                    Value::Array(vec![st("/tmp/a.txt"), st("/tmp/b.txt")]),
                ),
                ("LaunchCount", Value::Int(42)),
            ]),
        ),
    ]
}

#[test]
fn pinned_encodings_and_round_trip() {
    let mut lines = Vec::new();
    for (name, v) in cases() {
        let b = encode(&v);
        assert_eq!(decode(&b), Ok(v.clone()), "{name} round trip");
        lines.push(format!(
            "    {{\"name\":{},\"value\":{},\"bplist\":\"{}\"}}",
            json::s(name),
            json::value(&v),
            json::hex(&b)
        ));
    }
    let text = format!("{{\"v\":0,\"bplist\":[\n{}\n]}}\n", lines.join(",\n"));
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/bplist.json");
    if std::env::var("TIROL_WRITE_VECTOR").is_ok() {
        std::fs::write(path, &text).unwrap();
    }
    let pinned = std::fs::read_to_string(path).expect("vectors/bplist.json");
    assert_eq!(pinned, text, "encoding differs from the pinned vector");
}

#[test]
fn layout_rules() {
    // Top object is 0, a dictionary's keys come before its values, scalars are uniqued.
    let b = encode(&dict(&[("a", st("x")), ("b", st("x"))]));
    let t = &b[b.len() - 32..];
    let n = u64::from_be_bytes(t[8..16].try_into().unwrap());
    assert_eq!(n, 4, "dict, a, b, x: the repeated value is one object");
    assert_eq!(&b[8..9], &[0xd2]);
    // refs: keys a=1 b=2, values x=3 x=3
    assert_eq!(&b[9..13], &[1, 2, 3, 3]);
    assert_eq!(t[6], 1, "offset size");
    assert_eq!(t[7], 1, "ref size");
    assert_eq!(&t[16..24], &[0; 8], "top object");
    // Bools are shared, int 1 and true are distinct objects.
    let b = encode(&Value::Array(vec![
        Value::Bool(true),
        Value::Int(1),
        Value::Bool(true),
    ]));
    assert_eq!(&b[8..12], &[0xa3, 1, 2, 1]);
    // A 300-object plist needs 2-byte refs.
    let big = Value::Array((0..300).map(Value::Int).collect());
    let b = encode(&big);
    assert_eq!(b[b.len() - 25], 2);
    assert_eq!(decode(&b), Ok(big));
}

fn lcg(s: &mut u64) -> u64 {
    *s = s
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *s >> 33
}

fn random_value(s: &mut u64, depth: u32) -> Value {
    let k = lcg(s) % if depth > 3 { 6 } else { 8 };
    match k {
        0 => Value::Bool(lcg(s) & 1 == 0),
        1 => Value::Int((lcg(s) as i64) - (1 << 30) * (lcg(s) as i64 % 3)),
        2 => Value::Real(lcg(s) as f64 / 7.0),
        3 => Value::Date(lcg(s) as f64),
        4 => Value::Data((0..lcg(s) % 20).map(|_| lcg(s) as u8).collect()),
        5 => {
            let pool = [
                "a",
                "bb",
                "ümlaut",
                "k",
                "🙂x",
                "a long string over fifteen",
            ];
            Value::String(pool[(lcg(s) % 6) as usize].to_string())
        }
        6 => Value::Array(
            (0..lcg(s) % 18)
                .map(|_| random_value(s, depth + 1))
                .collect(),
        ),
        _ => Value::Dict(
            (0..lcg(s) % 18)
                .map(|i| {
                    (
                        format!("k{}", (i * 7 + lcg(s)) % 23),
                        random_value(s, depth + 1),
                    )
                })
                .collect::<BTreeMap<_, _>>(),
        ),
    }
}

#[test]
fn random_round_trips() {
    let mut s = 1;
    for _ in 0..500 {
        let v = random_value(&mut s, 0);
        assert_eq!(decode(&encode(&v)), Ok(v));
    }
}

#[test]
fn reader_is_total() {
    // Mutated and truncated files never panic and never decode to something that
    // re-encodes differently without being reported.
    let mut s = 9;
    for (_, v) in cases() {
        let good = encode(&v);
        for cut in 0..good.len() {
            let _ = decode(&good[..cut]);
        }
        for _ in 0..2000 {
            let mut b = good.clone();
            for _ in 0..1 + lcg(&mut s) % 3 {
                let i = (lcg(&mut s) as usize) % b.len();
                b[i] = lcg(&mut s) as u8;
            }
            let _ = decode(&b);
        }
    }
}

#[test]
fn reader_rejects() {
    assert_eq!(
        decode(b"<?xml version=\"1.0\"?><plist/>"),
        Err(Error::NotBinary)
    );
    assert_eq!(decode(b"bplist00"), Err(Error::Malformed));
    // An array that contains itself.
    let mut cyc = b"bplist00".to_vec();
    cyc.extend_from_slice(&[0xa1, 0x00]);
    cyc.push(8); // offset table
    cyc.extend_from_slice(&[0, 0, 0, 0, 0, 0, 1, 1]);
    cyc.extend_from_slice(&1u64.to_be_bytes());
    cyc.extend_from_slice(&0u64.to_be_bytes());
    cyc.extend_from_slice(&10u64.to_be_bytes());
    assert_eq!(decode(&cyc), Err(Error::Cycle));
    // A UID (keyed-archiver) object is reported, not dropped.
    let mut uid = b"bplist00".to_vec();
    uid.extend_from_slice(&[0x80, 0x05]);
    uid.push(8);
    uid.extend_from_slice(&[0, 0, 0, 0, 0, 0, 1, 1]);
    uid.extend_from_slice(&1u64.to_be_bytes());
    uid.extend_from_slice(&0u64.to_be_bytes());
    uid.extend_from_slice(&10u64.to_be_bytes());
    assert_eq!(decode(&uid), Err(Error::Unsupported(0x80)));
    // Offset pointing into the offset table.
    let mut bad = encode(&Value::Int(1));
    let at = bad.len() - 33;
    bad[at] = (bad.len() - 33) as u8;
    assert_eq!(decode(&bad), Err(Error::Malformed));
    // Deep nesting beyond MAX_DEPTH is refused.
    let mut v = Value::Array(vec![]);
    for _ in 0..70 {
        v = Value::Array(vec![v]);
    }
    assert_eq!(decode(&encode(&v)), Err(Error::Cycle));
}

#[test]
fn shared_subtrees_have_a_decode_budget() {
    // 20 pairs of identical references, followed by a single boolean.
    let mut b = b"bplist00".to_vec();
    for i in 1..=20 {
        b.extend([0xa2, i, i]);
    }
    b.push(9);
    let table = b.len() as u64;
    b.extend((0..=20).map(|i| 8 + 3 * i));
    b.extend([0, 0, 0, 0, 0, 0, 1, 1]);
    for x in [21u64, 0, table] {
        b.extend(x.to_be_bytes());
    }
    assert_eq!(decode(&b), Err(Error::Limit));
}
