//! The plist reader against files written by Python's plistlib (independent writer),
//! and against hostile input.
use tirol_launchd::plist::{parse, parse_binary, parse_xml, Value, MAX_DEPTH};

const XML: &[u8] = include_bytes!("../fixtures/every.xml.plist");
const BIN: &[u8] = include_bytes!("../fixtures/every.bin.plist");

fn strip_date(v: &Value) -> Value {
    // XML keeps the date text, binary the CF absolute time; compare them separately.
    match v {
        Value::Dict(d) => Value::Dict(
            d.iter()
                .filter(|(k, _)| k != "date")
                .map(|(k, x)| (k.clone(), strip_date(x)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[test]
fn xml_and_binary_agree() {
    let x = parse(XML).unwrap();
    let b = parse(BIN).unwrap();
    assert_eq!(strip_date(&x), strip_date(&b));
    assert_eq!(x.get("s").unwrap().as_str(), Some("café <&>"));
    assert_eq!(x.get("u").unwrap().as_str(), Some("日本"));
    assert_eq!(b.get("i").unwrap().as_int(), Some(-42));
    assert_eq!(b.get("big").unwrap().as_int(), Some(1 << 40));
    assert_eq!(b.get("r"), Some(&Value::Real(1.5)));
    assert_eq!(b.get("t").unwrap().as_bool(), Some(true));
    assert_eq!(
        b.get("d"),
        Some(&Value::Data(b"\x00\x01binary\xff".to_vec()))
    );
    assert_eq!(b.get("a").unwrap().as_array().unwrap().len(), 3);
    assert_eq!(
        x.get("date"),
        Some(&Value::DateText("2001-01-02T03:04:05Z".into()))
    );
    // 2001-01-02T03:04:05Z is 97445 s after the CF epoch.
    assert_eq!(b.get("date"), Some(&Value::Date(97445.0)));
}

#[test]
fn xml_details() {
    let v = parse_xml(b"<?xml version=\"1.0\"?><plist><dict><key>a</key><integer>0x10</integer><key>a</key><string>last</string><key>e</key><string/><key>n</key><string>&#65;&#x42;&lt;</string><!-- c --><key>dat</key><data>\n  AAEC\n</data></dict></plist>").unwrap();
    assert_eq!(
        v.get("a").unwrap().as_str(),
        Some("last"),
        "a duplicate key keeps the last value"
    );
    assert_eq!(v.get("e").unwrap().as_str(), Some(""));
    assert_eq!(v.get("n").unwrap().as_str(), Some("AB<"));
    assert_eq!(v.get("dat"), Some(&Value::Data(vec![0, 1, 2])));
}

#[test]
fn rejects_malformed() {
    for bad in [
        &b""[..],
        b"<plist>",
        b"<plist><dict><key>a</key></dict></plist>",
        b"<plist><dict><string>x</string></dict></plist>",
        b"<plist><integer>12x</integer></plist>",
        b"<plist><string>&bogus;</string></plist>",
        b"<plist><data>!!!</data></plist>",
        b"<plist><true/><true/></plist>",
        b"bplist00",
        b"bplist00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00",
    ] {
        assert!(parse(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
    }
}

#[test]
fn depth_is_bounded() {
    let mut s = String::from("<plist>");
    for _ in 0..MAX_DEPTH + 2 {
        s.push_str("<array>");
    }
    for _ in 0..MAX_DEPTH + 2 {
        s.push_str("</array>");
    }
    s.push_str("</plist>");
    assert_eq!(parse(s.as_bytes()), Err("too_deep"));
}

/// A binary plist whose array contains itself must not recurse forever.
#[test]
fn binary_cycle_is_rejected() {
    // objects: 0 = array [ref 0]
    let mut b = b"bplist00".to_vec();
    b.extend_from_slice(&[0xA1, 0x00]); // array of 1, ref 0
    let table = b.len();
    b.push(8); // offset of object 0
    let mut trailer = [0u8; 32];
    trailer[6] = 1; // offset int size
    trailer[7] = 1; // ref size
    trailer[15] = 1; // object count
    trailer[23] = 0; // top
    trailer[31] = table as u8;
    b.extend_from_slice(&trailer);
    assert_eq!(parse_binary(&b), Err("bplist_cycle"));
}

/// Mutations of valid files never panic (both readers, bounded work).
#[test]
fn mutated_inputs_do_not_panic() {
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for src in [XML, BIN] {
        for _ in 0..4000 {
            let mut b = src.to_vec();
            for _ in 0..1 + next() % 4 {
                let i = (next() as usize) % b.len();
                match next() % 3 {
                    0 => b[i] = next() as u8,
                    1 => b.truncate(i),
                    _ => b.insert(i, next() as u8),
                }
                if b.is_empty() {
                    break;
                }
            }
            let _ = parse(&b);
        }
    }
}
