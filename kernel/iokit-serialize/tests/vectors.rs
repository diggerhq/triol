//! Positive evidence: hand-written vectors decode to the expected typed values and
//! re-encode byte for byte in both formats; built trees round-trip; the recorded vector
//! file matches.
mod common;
use common::*;
use tirol_iokit_serialize::*;

#[test]
fn hand_vectors_roundtrip_both_formats() {
    for v in hand_vectors() {
        assert_eq!(bin_roundtrip(&v.binary), v.typed, "{} binary", v.id);
        assert_eq!(xml_roundtrip(v.xml.as_bytes()), v.typed, "{} xml", v.id);
        // Binary decode -> XML encode gives the kernel's XML for the same tree.
        let mut a = Arena::new();
        let mut doc = a.doc();
        binary::decode(&v.binary, &Limits::DEFAULT, &mut doc).unwrap();
        assert_eq!(xml_encode(&doc), v.xml.as_bytes(), "{} bin->xml", v.id);
        // XML decode -> binary encode gives the kernel's blob (keys interned as OSSymbols).
        let mut a = Arena::new();
        let mut doc = a.doc();
        xml::decode(v.xml.as_bytes(), &Limits::DEFAULT, &mut doc).unwrap();
        assert_eq!(hex(&bin_encode(&doc)), hex(&v.binary), "{} xml->bin", v.id);
    }
}

#[test]
fn accessors() {
    let v = &hand_vectors()[0];
    let mut a = Arena::new();
    let mut doc = a.doc();
    let root = binary::decode(&v.binary, &Limits::DEFAULT, &mut doc).unwrap();
    assert_eq!(doc.kind(root), Some(Kind::Dict));
    assert_eq!(doc.count(root), 2);
    assert_eq!(doc.get(root, b"a").and_then(|x| doc.boolean(x)), Some(true));
    let arr = doc.get(root, b"b").unwrap();
    assert_eq!(doc.kind(arr), Some(Kind::Array));
    let n = doc.children(arr).next().unwrap();
    assert_eq!(doc.number(n), Some((32, 42)));
    assert_eq!(doc.get(root, b"zz"), None);
}

fn rich(b: &mut Builder) -> Result<NodeId, Error> {
    // Shaped like an IOPlatformExpertDevice property table.
    b.begin(Kind::Dict, None)?;
    b.symbol(b"IOPlatformUUID")?;
    b.string(b"00000000-0000-0000-0000-000000000000")?;
    b.symbol(b"compatible")?;
    let compat = b.data(b"tirol-virt\0")?;
    b.symbol(b"IOBusyInterest")?;
    b.string(b"IOCommand is not serializable")?;
    b.symbol(b"model")?;
    b.reference(compat)?;
    b.symbol(b"IOInterruptControllers")?;
    b.begin(Kind::Array, None)?;
    b.string(b"IOInterruptController00000000")?;
    b.string(b"a<b&c>d")?;
    b.end()?;
    b.symbol(b"IOPlatformSerialNumber")?;
    b.string(b"")?;
    b.symbol(b"sizes")?;
    b.begin(Kind::Dict, None)?;
    for (k, bits, v) in [
        (&b"u8"[..], 8u8, 0xffu64),
        (b"u16", 16, 0x1234),
        (b"u32", 32, 0),
        (b"u64", 64, u64::MAX),
        (b"u12", 12, 0xfff),
    ] {
        b.symbol(k)?;
        b.number(bits, v)?;
    }
    b.symbol(b"model")?; // the same OSSymbol as the outer key: a reference
    b.number(32, 7)?;
    b.end()?;
    b.symbol(b"flags")?;
    b.begin(Kind::Set, None)?;
    b.boolean(true)?;
    b.boolean(false)?;
    b.string(b"model")?;
    b.end()?;
    b.symbol(b"enabled")?;
    b.boolean(true)?; // the kOSBooleanTrue seen in the set: a reference
    b.symbol(b"empty")?;
    b.empty(Kind::Dict)?;
    b.symbol(b"emptyset")?;
    b.empty(Kind::Set)?;
    b.symbol(b"data-lengths")?;
    b.begin(Kind::Array, None)?;
    for n in 0..=5 {
        b.data(&[0xa5; 5][..n])?;
    }
    b.end()?;
    b.end()
}

#[test]
fn built_tree_roundtrips() {
    let mut a = Arena::new();
    let mut doc = a.doc();
    let mut b = Builder::new(&mut doc, Limits::DEFAULT).kernel_like();
    rich(&mut b).unwrap();
    b.finish().unwrap();
    let blob = bin_encode(&doc);
    let text = xml_encode(&doc);
    let t = typed_string(&doc);
    assert!(t.contains("\"flags\"=set[true,false,\"model\"]"), "{t}");
    assert!(t.contains("\"model\"=<7469726f6c2d7669727400>"), "{t}");
    assert!(t.contains("\"u12\"=n12:0xfff"), "{t}");
    // Repeated symbol and boolean are references in the binary form.
    let refs = blob.chunks(4).filter(|w| w[3] & 0x7f == 0x0c).count();
    assert!(refs >= 3, "expected references, got {refs}");
    assert_eq!(bin_roundtrip(&blob), t);
    assert_eq!(xml_roundtrip(&text), t);
    // XML -> binary reproduces the kernel's blob, references included.
    let mut a2 = Arena::new();
    let mut doc2 = a2.doc();
    xml::decode(&text, &Limits::DEFAULT, &mut doc2).unwrap();
    assert_eq!(hex(&bin_encode(&doc2)), hex(&blob));
}

#[test]
fn xml_refuses_reference_to_key() {
    // A value that is a reference to a key symbol has no ID in the kernel's XML.
    let mut a = Arena::new();
    let mut doc = a.doc();
    let mut b = Builder::new(&mut doc, Limits::DEFAULT).kernel_like();
    b.begin(Kind::Dict, None).unwrap();
    b.symbol(b"k").unwrap();
    b.symbol(b"k").unwrap();
    b.end().unwrap();
    b.finish().unwrap();
    let mut out = [0u8; 256];
    assert_eq!(
        xml::encode(&doc, &mut out),
        Err(Error::Unsupported("xml_reference_to_key"))
    );
}

fn nested(depth: usize) -> (Vec<u8>, Vec<u8>) {
    let mut w = vec![0xd3u32];
    let mut x = String::new();
    for i in 0..depth {
        w.push(0x8200_0001);
        x.push_str(&format!("<array ID=\"{i}\">"));
    }
    w.push(0x8b00_0001);
    x.push_str("<true/>");
    for _ in 0..depth {
        x.push_str("</array>");
    }
    x.push('\0');
    (words(&w), x.into_bytes())
}

#[test]
fn depth_63_accepted() {
    let (blob, text) = nested(63);
    let t = bin_roundtrip(&blob);
    assert_eq!(xml_roundtrip(&text), t);
    assert!(t.starts_with(&"[".repeat(63)));
}

#[test]
fn cf_style_plist_decodes() {
    let text = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<!-- comment -->\n<dict>\n\t<key>a</key>\n\t<true/>\n\t<key>b</key>\n\t<array>\n\t\t<integer size=\"32\">42</integer>\n\t</array>\n</dict>\n</plist>\n\0";
    let mut a = Arena::new();
    let mut doc = a.doc();
    xml::decode(text, &Limits::DEFAULT, &mut doc).unwrap();
    assert_eq!(typed_string(&doc), hand_vectors()[0].typed);
    // Re-encoding gives the kernel's canonical text.
    assert_eq!(xml_encode(&doc), hand_vectors()[0].xml.as_bytes());
}

#[test]
fn xml_lenient_values() {
    let cases: &[(&str, &str)] = &[
        ("<integer>-1</integer>", "n64:0xffffffffffffffff"),
        ("<integer size=\"8\">-1</integer>", "n8:0xff"),
        ("<integer size=\"8\">0x1ff</integer>", "n8:0xff"),
        ("<integer size=\"0x10\">65</integer>", "n16:0x41"),
        ("<integer/>", "n64:0x0"),
        ("<data>AQID\n BA==</data>", "<01020304>"),
        ("<data>AQIDBA</data>", "<010203>"),
        ("<data format=\"hex\">01 0a\nff</data>", "<010aff>"),
        ("<data/>", "<>"),
        ("<string/>", "\"\""),
        ("<string>tab\there</string>", "\"tab\\x09here\""),
        ("<dict/>", "{}"),
        ("<set></set>", "set[]"),
        (
            "<array ID=\"-1\"><string ID=\"07\">x</string><reference IDREF=\"7\"/></array>",
            "[\"x\",\"x\"]",
        ),
    ];
    for (x, want) in cases {
        let mut a = Arena::new();
        let mut doc = a.doc();
        let text = format!("{x}\0");
        xml::decode(text.as_bytes(), &Limits::DEFAULT, &mut doc)
            .unwrap_or_else(|e| panic!("{x}: {e:?}"));
        assert_eq!(typed_string(&doc), *want, "{x}");
    }
}

#[test]
fn recorded_vectors_match() {
    let got = vectors_json();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::write(path, &got).unwrap();
    }
    let want = std::fs::read_to_string(path).expect("vectors/v0.json");
    assert_eq!(
        want, got,
        "vectors/v0.json differs; rerun with TIROL_WRITE_VECTOR=1 after review"
    );
}

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn vectors_json() -> String {
    let mut s = String::from("{\n  \"v\": 0,\n  \"ticket\": \"K07-1\",\n  \"vectors\": [\n");
    let vs = hand_vectors();
    for (i, v) in vs.iter().enumerate() {
        s.push_str(&format!(
            "    {{\"id\": \"{}\", \"status\": \"verified\", \"source\": \"hand-written from the documented format\", \"binary\": \"{}\", \"xml\": \"{}\", \"typed\": \"{}\"}}{}\n",
            v.id,
            hex(&v.binary),
            hex(v.xml.as_bytes()),
            esc(v.typed),
            if i + 1 < vs.len() { "," } else { "" }
        ));
    }
    s.push_str("  ],\n  \"negatives\": [\n");
    let ns = common_negatives();
    for (i, (id, blob, e)) in ns.iter().enumerate() {
        s.push_str(&format!(
            "    {{\"id\": \"{}\", \"binary\": \"{}\", \"ioreturn\": \"0x{:08x}\"}}{}\n",
            id,
            hex(blob),
            e,
            if i + 1 < ns.len() { "," } else { "" }
        ));
    }
    s.push_str("  ],\n  \"pending\": [\n");
    let pending = [
        "mac-IOPlatformExpertDevice-properties-bin",
        "mac-IOPlatformExpertDevice-properties-xml",
        "mac-IOUSBHostDevice-properties-bin",
        "mac-IOPCIDevice-properties-bin",
    ];
    for (i, p) in pending.iter().enumerate() {
        s.push_str(&format!(
            "    {{\"id\": \"{}\", \"status\": \"PENDING\", \"needs\": \"Mac capture of the io_registry_entry_get_properties_bin reply; check with: cargo run --example roundtrip -- <blob>\"}}{}\n",
            p,
            if i + 1 < pending.len() { "," } else { "" }
        ));
    }
    s.push_str("  ]\n}\n");
    s
}

/// Recorded binary negatives: (id, blob, IOReturn). Checked here and in tests/negative.rs.
fn common_negatives() -> Vec<(&'static str, Vec<u8>, u32)> {
    let a = &hand_vectors()[0].binary;
    let (deep, _) = nested(64);
    let mut out = vec![
        ("truncated-last-word", a[..a.len() - 4].to_vec()),
        ("truncated-mid-number", a[..a.len() - 8].to_vec()),
        ("over-deep-64", deep),
        ("trailing-word", [a.as_slice(), &[0; 4]].concat()),
        ("nonzero-padding", {
            let mut b = a.clone();
            b[13] = 1;
            b
        }),
    ];
    let mut r = Vec::new();
    for (id, blob) in out.drain(..) {
        let e = bin_err(&blob, &Limits::DEFAULT);
        r.push((id, blob, e.io_return()));
    }
    r.push((
        "indexed-signature",
        words(&[0xd4, 0x8b00_0001]),
        bin_err(&words(&[0xd4, 0x8b00_0001]), &Limits::DEFAULT).io_return(),
    ));
    r
}
