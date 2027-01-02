//! Negative evidence: truncated, over-deep, malformed, non-canonical and over-limit input
//! is refused with the right IOReturn, and the document is left empty (never partial).
mod common;
use common::*;
use tirol_iokit_serialize::*;

const D: Limits = Limits::DEFAULT;

#[test]
fn every_truncation_is_refused() {
    for v in hand_vectors() {
        for cut in 0..v.binary.len() {
            let e = bin_err(&v.binary[..cut], &D);
            assert_eq!(
                e.io_return(),
                IO_RETURN_BAD_ARGUMENT,
                "{} binary cut {cut}",
                v.id
            );
        }
        let x = v.xml.as_bytes();
        for cut in 0..x.len() {
            // A cut that keeps the NUL, as a truncated-then-terminated copy would.
            if cut + 1 < x.len() {
                let t = [&x[..cut], &[0u8][..]].concat();
                let e = xml_err(&t, &D);
                assert_eq!(
                    e.io_return(),
                    IO_RETURN_BAD_ARGUMENT,
                    "{} xml cut {cut}",
                    v.id
                );
            }
            // Without any NUL.
            let e = xml_err(&x[..cut], &D);
            assert_eq!(
                e.io_return(),
                IO_RETURN_BAD_ARGUMENT,
                "{} xml raw cut {cut}",
                v.id
            );
        }
    }
}

fn nested(depth: usize) -> (Vec<u8>, Vec<u8>) {
    let mut w = vec![0xd3u32];
    let mut x = String::new();
    w.extend(std::iter::repeat_n(0x8200_0001, depth));
    x.push_str(&"<array>".repeat(depth));
    w.push(0x8b00_0001);
    x.push_str("<true/>");
    x.push_str(&"</array>".repeat(depth));
    x.push('\0');
    (words(&w), x.into_bytes())
}

#[test]
fn over_deep_is_refused() {
    for depth in [64, 65, 1000] {
        let (blob, text) = nested(depth);
        assert_eq!(why(bin_err(&blob, &D)), "nested deeper than max_depth");
        assert_eq!(why(xml_err(&text, &D)), "nested deeper than max_depth");
    }
    // A caller limit below the cap applies too.
    let lim = Limits { max_depth: 3, ..D };
    let (blob, text) = nested(4);
    assert_eq!(why(bin_err(&blob, &lim)), "nested deeper than max_depth");
    assert_eq!(why(xml_err(&text, &lim)), "nested deeper than max_depth");
    // And a limit above the cap is clamped.
    let lim = Limits {
        max_depth: 1 << 20,
        ..D
    };
    let (blob, _) = nested(65);
    assert_eq!(why(bin_err(&blob, &lim)), "nested deeper than max_depth");
}

fn bin_why(w: &[u32]) -> &'static str {
    why(bin_err(&words(w), &D))
}

#[test]
fn binary_malformed() {
    let cases: &[(&str, &[u32], &str)] = &[
        (
            "bad signature",
            &[0xd2, 0x8b00_0001],
            "not a binary serialization",
        ),
        ("odd length", &[], "truncated signature"),
        ("no object", &[0xd3], "truncated"),
        (
            "nonzero padding",
            &[0xd3, 0x8800_0002, 0x0100_0061],
            "nonzero padding",
        ),
        (
            "symbol without NUL",
            &[0xd3, 0x8800_0002, 0x0000_6261],
            "symbol without its NUL",
        ),
        (
            "fewer entries",
            &[0xd3, 0x8200_0002, 0x8b00_0001],
            "fewer entries than the collection declares",
        ),
        (
            "more entries",
            &[0xd3, 0x8200_0001, 0x0b00_0001, 0x8b00_0000],
            "more entries than the collection declares",
        ),
        (
            "END on a key",
            &[0xd3, 0x8100_0001, 0x8800_0002, 0x61],
            "dictionary key without a value",
        ),
        (
            "forward reference",
            &[0xd3, 0x8200_0001, 0x8c00_0005],
            "reference to a later object",
        ),
        (
            "reference to self",
            &[0xd3, 0x8c00_0000],
            "reference to a later object",
        ),
        (
            "reference to open ancestor",
            &[0xd3, 0x8200_0001, 0x8c00_0000],
            "reference to an unfinished collection",
        ),
        (
            "duplicate key",
            &[
                0xd3,
                0x8100_0002,
                0x0800_0002,
                0x61,
                0x0b00_0001,
                0x0800_0002,
                0x61,
                0x8b00_0000,
            ],
            "duplicate dictionary key",
        ),
        (
            "duplicate key by reference",
            &[
                0xd3,
                0x8100_0002,
                0x0800_0002,
                0x61,
                0x0b00_0001,
                0x0c00_0001,
                0x8b00_0000,
            ],
            "duplicate dictionary key",
        ),
        (
            "duplicate set member",
            &[0xd3, 0x8300_0002, 0x0b00_0001, 0x8c00_0001],
            "duplicate set member",
        ),
        (
            "trailing bytes",
            &[0xd3, 0x8b00_0001, 0],
            "bytes after the top-level object",
        ),
        (
            "second top-level object",
            &[0xd3, 0x8b00_0001, 0x8b00_0001],
            "bytes after the top-level object",
        ),
        (
            "number size 0",
            &[0xd3, 0x8400_0000, 0, 0],
            "number size outside 1..=64",
        ),
        (
            "number size 65",
            &[0xd3, 0x8400_0041, 0, 0],
            "number size outside 1..=64",
        ),
        (
            "number wider than size",
            &[0xd3, 0x8400_0008, 0x100, 0],
            "number wider than its size",
        ),
        ("number truncated", &[0xd3, 0x8400_0020, 0x2a], "truncated"),
        (
            "boolean length 2",
            &[0xd3, 0x8b00_0002],
            "boolean length not 0 or 1",
        ),
        ("unknown type", &[0xd3, 0x8d00_0000], "unknown object type"),
        ("type 0", &[0xd3, 0x8000_0000], "unknown object type"),
        (
            "root without END",
            &[0xd3, 0x0b00_0001],
            "top-level object without END",
        ),
        (
            "collection root without END",
            &[0xd3, 0x0200_0001, 0x8b00_0001],
            "top-level object without END",
        ),
        (
            "number key",
            &[0xd3, 0x8100_0001, 0x0400_0008, 1, 0, 0x8b00_0001],
            "dictionary key is not a string",
        ),
        (
            "NUL inside a string",
            &[0xd3, 0x8900_0003, 0x0062_0061],
            "NUL inside a string",
        ),
        (
            "data longer than input",
            &[0xd3, 0x8a00_1000, 0],
            "truncated",
        ),
    ];
    for (name, w, want) in cases {
        assert_eq!(bin_why(w), *want, "{name}");
    }
    // The length must be a multiple of four.
    let mut b = words(&[0xd3, 0x8b00_0001]);
    b.push(0);
    assert_eq!(why(bin_err(&b, &D)), "length not a multiple of four");
}

#[test]
fn binary_unsupported() {
    for (w, what) in [
        (&[0xd4u32, 0x8b00_0001][..], "indexed_binary"),
        (&[0xd3, 0x8400_001f, 0, 0], "floating_point_number"),
        (&[0xd3, 0x8400_003f, 0, 0], "floating_point_number"),
    ] {
        let e = bin_err(&words(w), &D);
        assert_eq!(e, Error::Unsupported(what));
        assert_eq!(e.io_return(), IO_RETURN_UNSUPPORTED);
    }
}

#[test]
fn error_offsets_point_at_the_object() {
    let e = bin_err(&words(&[0xd3, 0x8200_0001, 0x8d00_0000]), &D);
    assert_eq!(
        e,
        Error::BadArgument {
            at: 8,
            why: "unknown object type"
        }
    );
}

#[test]
fn xml_malformed() {
    let cases: &[(&str, &str)] = &[
        ("<string>a&quot;b</string>", "unknown entity"),
        ("<string>a&amp</string>", "unknown entity"),
        ("<array></dict>", "mismatched end tag"),
        (
            "<array><true/></array></array>",
            "content after the top-level object",
        ),
        ("<string>x</key>", "mismatched end tag"),
        (
            "<array><reference IDREF=\"1\"/><string ID=\"1\">x</string></array>",
            "IDREF to an unknown or unfinished ID",
        ),
        (
            "<array ID=\"0\"><reference IDREF=\"0\"/></array>",
            "IDREF to an unknown or unfinished ID",
        ),
        (
            "<array><reference IDREF=\"-1\"/></array>",
            "IDREF to an unknown or unfinished ID",
        ),
        (
            "<dict><key>a</key><true/><key>a</key><false/></dict>",
            "duplicate dictionary key",
        ),
        ("<array><key>a</key></array>", "key outside a dictionary"),
        ("<key>a</key>", "key outside a dictionary"),
        (
            "<dict><string>a</string><true/></dict>",
            "dictionary entry without a key",
        ),
        (
            "<dict><key>a</key></dict>",
            "dictionary key without a value",
        ),
        ("<dict><key/><true/></dict>", "empty key tag"),
        (
            "<dict><key>a</key><reference IDREF=\"0\"></reference></dict>",
            "IDREF on a non-empty tag",
        ),
        ("<real>1.0</real>", "unknown element"),
        ("<true/><true/>", "content after the top-level object"),
        ("<true/>x", "text outside an element"),
        ("<true></true>", "boolean must be an empty tag"),
        ("<string IDX=\"1\">a</string>", "unknown ID attribute"),
        (
            "<integer size=\"65\">1</integer>",
            "integer size outside 1..=64",
        ),
        (
            "<integer size=\"0\">1</integer>",
            "integer size outside 1..=64",
        ),
        ("<integer>0x1G</integer>", "bad integer"),
        ("<integer>12 </integer>", "bad integer"),
        ("<data format=\"hex\">0A</data>", "bad hex data"),
        ("<data format=\"hex\">012</data>", "odd hex data"),
        ("<array>\r\n</array>", "text outside an element"),
        ("<string>never closed", "unterminated element"),
        ("<array>", "unterminated collection"),
        ("", "no object"),
        ("<!-- only a comment -->", "no object"),
        ("<!-- unterminated", "unterminated comment"),
        ("<?xml", "unterminated processing instruction"),
        ("<!1>", "bad declaration"),
        ("<1a/>", "bad tag name"),
        ("<string a=b>x</string>", "attribute value not quoted"),
        ("<string a>x</string>", "bad attribute"),
        ("<aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/>", "name too long"),
        (
            "<string a=\"0123456789012345678901234567890\">x</string>",
            "attribute value too long",
        ),
        ("<set><true/><true/></set>", "duplicate set member"),
        (
            "<set ID=\"0\"><string ID=\"1\">x</string><reference IDREF=\"1\"/></set>",
            "duplicate set member",
        ),
        ("</array>", "mismatched end tag"),
        ("<array/ >", "bad tag"),
    ];
    for (x, want) in cases {
        let t = format!("{x}\0");
        assert_eq!(why(xml_err(t.as_bytes(), &D)), *want, "{x}");
    }
    let attrs: String = (0..32).map(|i| format!(" a{i}=\"1\"")).collect();
    let t = format!("<true{attrs}/>\0");
    assert_eq!(why(xml_err(t.as_bytes(), &D)), "too many attributes");
    assert_eq!(why(xml_err(b"<true/>", &D)), "XML without its NUL");
    assert_eq!(why(xml_err(b"<true/>\0\0", &D)), "NUL inside XML");
    assert_eq!(
        why(xml_err(b"<string>a\0b</string>\0", &D)),
        "NUL inside XML"
    );
}

#[test]
fn limits() {
    let a = &hand_vectors()[0];
    let r = &hand_vectors()[2];
    // 6 objects in vector A: dict, "a", true, "b", array, number.
    let lim = Limits {
        max_objects: 5,
        ..D
    };
    assert_eq!(
        why(bin_err(&a.binary, &lim)),
        "more objects than max_objects"
    );
    assert_eq!(
        why(xml_err(a.xml.as_bytes(), &lim)),
        "more objects than max_objects"
    );
    let lim = Limits {
        max_objects: 6,
        ..D
    };
    let mut ar = Arena::new();
    let mut doc = ar.doc();
    binary::decode(&a.binary, &lim, &mut doc).unwrap();

    let lim = Limits {
        max_input: a.binary.len() - 1,
        ..D
    };
    assert_eq!(why(bin_err(&a.binary, &lim)), "input larger than max_input");
    assert_eq!(
        why(xml_err(a.xml.as_bytes(), &Limits { max_input: 10, ..D })),
        "input larger than max_input"
    );

    let lim = Limits { max_refs: 0, ..D };
    assert_eq!(
        why(bin_err(&r.binary, &lim)),
        "more references than max_refs"
    );
    assert_eq!(
        why(xml_err(r.xml.as_bytes(), &lim)),
        "more references than max_refs"
    );
}

#[test]
fn arena_and_output_exhaustion() {
    let a = &hand_vectors()[0];
    for (n, h) in [(4, 64), (64, 1), (0, 0)] {
        let mut ar = Arena::sized(n, h);
        let mut doc = ar.doc();
        let e = binary::decode(&a.binary, &D, &mut doc).unwrap_err();
        assert_eq!(e.io_return(), IO_RETURN_NO_MEMORY, "{n}/{h}");
        assert!(doc.is_empty() && doc.root().is_none());
        let e = xml::decode(a.xml.as_bytes(), &D, &mut doc).unwrap_err();
        assert_eq!(e.io_return(), IO_RETURN_NO_MEMORY, "xml {n}/{h}");
        assert!(doc.is_empty());
    }
    let mut ar = Arena::new();
    let mut doc = ar.doc();
    binary::decode(&a.binary, &D, &mut doc).unwrap();
    for cap in [0, 4, a.binary.len() - 1] {
        let mut out = vec![0u8; cap];
        assert_eq!(binary::encode(&doc, &mut out), Err(Error::NoSpace));
    }
    let mut out = vec![0u8; a.xml.len() - 1];
    assert_eq!(xml::encode(&doc, &mut out), Err(Error::NoSpace));
    assert_eq!(IO_RETURN_NO_SPACE, Error::NoSpace.io_return());
    let mut out = vec![0u8; a.typed.len() - 1];
    assert_eq!(typed(&doc, &mut out), Err(Error::NoSpace));
}

#[test]
fn builder_rules() {
    let mut ar = Arena::new();
    let mut doc = ar.doc();
    let mut b = Builder::new(&mut doc, D);
    assert_eq!(why(b.end().unwrap_err()), "end without an open collection");
    assert_eq!(
        why(b.begin(Kind::String, None).unwrap_err()),
        "not a collection"
    );
    assert_eq!(why(b.empty(Kind::Data).unwrap_err()), "not a collection");
    assert_eq!(
        why(b.number(0, 0).unwrap_err()),
        "number size outside 1..=64"
    );
    assert_eq!(
        why(b.number(8, 256).unwrap_err()),
        "number wider than its size"
    );
    assert_eq!(why(b.string(b"a\0").unwrap_err()), "NUL inside a string");
    assert_eq!(
        why(b.reference(0).unwrap_err()),
        "reference to a later object"
    );
    let d = b.begin(Kind::Dict, None).unwrap();
    assert_eq!(
        why(b.reference(d).unwrap_err()),
        "reference to an unfinished collection"
    );
    assert_eq!(
        why(b.number(8, 1).unwrap_err()),
        "dictionary key is not a string"
    );
    b.symbol(b"k").unwrap();
    assert_eq!(why(b.end().unwrap_err()), "dictionary key without a value");
    b.boolean(true).unwrap();
    b.end().unwrap();
    assert_eq!(
        why(b.boolean(true).unwrap_err()),
        "more than one top-level object"
    );
    b.finish().unwrap();
    let mut b = Builder::new(&mut doc, D);
    b.begin(Kind::Array, None).unwrap();
    assert_eq!(why(b.finish().unwrap_err()), "unterminated collection");
    let b = Builder::new(&mut doc, D);
    assert_eq!(why(b.finish().unwrap_err()), "no object");
}

#[test]
fn encode_empty_doc_refused() {
    let mut ar = Arena::new();
    let doc = ar.doc();
    let mut out = [0u8; 64];
    assert!(binary::encode(&doc, &mut out).is_err());
    assert!(xml::encode(&doc, &mut out).is_err());
}

/// Deterministic mutation sweep: no input panics, a refused input leaves the document
/// empty, and every binary input that is accepted re-encodes to exactly itself.
#[test]
fn mutation_sweep() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut ar = Arena::new();
    let mut out = vec![0u8; 1 << 16];
    let (mut ok_bin, mut ok_xml) = (0, 0);
    for v in hand_vectors() {
        for _ in 0..3000 {
            let mut b = v.binary.clone();
            for _ in 0..1 + rnd() % 3 {
                let i = (rnd() as usize) % b.len();
                b[i] = match rnd() % 4 {
                    0 => b[i] ^ (1 << (rnd() % 8)),
                    1 => 0,
                    2 => 0x80,
                    _ => rnd() as u8,
                };
            }
            let mut doc = ar.doc();
            match binary::decode(&b, &D, &mut doc) {
                Ok(_) => {
                    ok_bin += 1;
                    let n = binary::encode(&doc, &mut out).unwrap();
                    assert_eq!(hex(&out[..n]), hex(&b), "accepted input must be canonical");
                    let _ = xml::encode(&doc, &mut out);
                }
                Err(_) => assert!(doc.is_empty() && doc.root().is_none()),
            }
            let mut x = v.xml.as_bytes().to_vec();
            let i = (rnd() as usize) % (x.len() - 1);
            x[i] = b"<>/\"=&x0 \n-"[(rnd() % 11) as usize];
            let mut doc = ar.doc();
            match xml::decode(&x, &D, &mut doc) {
                Ok(_) => {
                    ok_xml += 1;
                    binary::encode(&doc, &mut out).unwrap();
                    let _ = typed(&doc, &mut out);
                }
                Err(_) => assert!(doc.is_empty()),
            }
        }
    }
    // Some mutations (e.g. in payload bytes) stay valid, so both paths are exercised.
    assert!(ok_bin > 0 && ok_xml > 0, "{ok_bin} {ok_xml}");
}
