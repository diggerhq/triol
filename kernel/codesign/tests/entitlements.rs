mod common;
use common::*;
use tirol_codesign::entitlements::{Der, Value, Xml};

#[test]
fn xml_and_der_agree() {
    let x = Xml::parse(XML_ENT.as_bytes()).unwrap();
    let d_bytes = der_ent();
    let d = Der::parse(&d_bytes).unwrap();
    for e in [&x.get("get-task-allow"), &d.get("get-task-allow")] {
        assert_eq!(*e, Some(Value::Bool(true)));
    }
    assert_eq!(x.get("org.tirol.name"), Some(Value::String(b"k08")));
    assert_eq!(d.get("org.tirol.name"), Some(Value::String(b"k08")));
    assert_eq!(x.get("org.tirol.list"), Some(Value::Array));
    assert_eq!(d.get("org.tirol.list"), Some(Value::Array));
    assert_eq!(x.get("missing"), None);
    assert_eq!((x.len(), d.len()), (3, 3));
    assert!(Xml::parse(b"<plist version=\"1.0\"><dict/></plist>\0")
        .unwrap()
        .is_empty());
}

#[test]
fn xml_malformed() {
    for bad in [
        "",
        "<dict></dict>",
        "<plist><dict><key>a</key></dict></plist>",
        "<plist><dict><key>a</key><true/></plist>",
        "<plist><dict><true/></dict></plist>",
        "<plist><dict><key>a</key><integer>1x</integer></dict></plist>",
        "<plist><dict><key>a</key><maybe/></dict></plist>",
        "<plist><dict></dict></plist><plist/>",
        "<plist><dict><key>a</key><string>x</dict></plist>",
    ] {
        assert!(Xml::parse(bad.as_bytes()).is_err(), "{bad:?}");
    }
    let deep = format!(
        "<plist><dict><key>a</key>{}{}</dict></plist>",
        "<array>".repeat(40),
        "</array>".repeat(40)
    );
    assert!(Xml::parse(deep.as_bytes()).is_err());
}

#[test]
fn der_malformed() {
    let good = der_ent();
    let mut cases: Vec<Vec<u8>> = vec![vec![], good[..good.len() - 1].to_vec()];
    let mut g = good.clone();
    g[0] = 0x31; // bare SET (ldid 2.1.5 form)
    cases.push(g);
    let mut g = good.clone();
    g[4] = 2; // version 2
    cases.push(g);
    // BER boolean true (0x01) instead of DER 0xff.
    let i = good
        .windows(3)
        .position(|w| w == [0x01, 0x01, 0xff])
        .unwrap();
    let mut g = good.clone();
    g[i + 2] = 0x01;
    cases.push(g);
    let mut g = good.clone();
    g.push(0);
    cases.push(g);
    for c in cases {
        assert!(Der::parse(&c).is_err(), "{c:02x?}");
    }
}
