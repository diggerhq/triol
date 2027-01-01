#![allow(dead_code)]
use tirol_iokit_serialize::*;

pub const NODES: usize = 1 << 14;
pub const HEAP: usize = 1 << 16;

/// Arena storage for one document.
pub struct Arena {
    pub nodes: Vec<Node>,
    pub heap: Vec<u8>,
}

impl Arena {
    pub fn new() -> Self {
        Self::sized(NODES, HEAP)
    }
    pub fn sized(n: usize, h: usize) -> Self {
        Arena {
            nodes: vec![Node::EMPTY; n],
            heap: vec![0; h],
        }
    }
    pub fn doc(&mut self) -> Doc<'_> {
        Doc::new(&mut self.nodes, &mut self.heap)
    }
}

/// Little-endian bytes of 32-bit words, the way OSSerializeBinary lays keys out.
pub fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

pub fn typed_string(doc: &Doc) -> String {
    let mut out = vec![0u8; 1 << 16];
    let n = typed(doc, &mut out).expect("typed");
    String::from_utf8(out[..n].to_vec()).unwrap()
}

pub fn bin_encode(doc: &Doc) -> Vec<u8> {
    let mut out = vec![0u8; 1 << 20];
    let n = binary::encode(doc, &mut out).expect("binary encode");
    out.truncate(n);
    out
}

pub fn xml_encode(doc: &Doc) -> Vec<u8> {
    let mut out = vec![0u8; 1 << 20];
    let n = xml::encode(doc, &mut out).expect("xml encode");
    out.truncate(n);
    out
}

/// Decode a binary blob, check it re-encodes byte for byte, return its typed form.
pub fn bin_roundtrip(blob: &[u8]) -> String {
    let mut a = Arena::new();
    let mut doc = a.doc();
    binary::decode(blob, &Limits::DEFAULT, &mut doc).expect("binary decode");
    assert_eq!(hex(&bin_encode(&doc)), hex(blob), "binary re-encode");
    typed_string(&doc)
}

/// Decode kernel XML, check it re-encodes byte for byte, return its typed form.
pub fn xml_roundtrip(text: &[u8]) -> String {
    let mut a = Arena::new();
    let mut doc = a.doc();
    xml::decode(text, &Limits::DEFAULT, &mut doc).expect("xml decode");
    assert_eq!(
        String::from_utf8_lossy(&xml_encode(&doc)),
        String::from_utf8_lossy(text),
        "xml re-encode"
    );
    typed_string(&doc)
}

pub fn bin_err(blob: &[u8], lim: &Limits) -> Error {
    let mut a = Arena::new();
    let mut doc = a.doc();
    // Pre-fill so a failed decode must clear it.
    binary::decode(&words(&[0xd3, 0x8b00_0001]), &Limits::DEFAULT, &mut doc).unwrap();
    let e = binary::decode(blob, lim, &mut doc).expect_err("decode should fail");
    assert!(doc.is_empty() && doc.root().is_none() && doc.heap_used() == 0);
    e
}

pub fn xml_err(text: &[u8], lim: &Limits) -> Error {
    let mut a = Arena::new();
    let mut doc = a.doc();
    xml::decode(b"<true/>\0", &Limits::DEFAULT, &mut doc).unwrap();
    let e = xml::decode(text, lim, &mut doc).expect_err("decode should fail");
    assert!(doc.is_empty() && doc.root().is_none() && doc.heap_used() == 0);
    e
}

pub fn why(e: Error) -> &'static str {
    match e {
        Error::BadArgument { why, .. } => why,
        e => panic!("expected BadArgument, got {e:?}"),
    }
}

/// Hand-written vectors from the documented format (see README). Each is
/// (id, binary words, kernel XML, typed form).
pub struct Vector {
    pub id: &'static str,
    pub binary: Vec<u8>,
    pub xml: &'static str,
    pub typed: &'static str,
}

pub fn hand_vectors() -> Vec<Vector> {
    vec![
        Vector {
            id: "hand-dict-bool-array-number",
            binary: words(&[
                0x0000_00d3,
                0x8100_0002, // dict, END, 2 pairs
                0x0800_0002, // symbol "a\0"
                0x0000_0061,
                0x0b00_0001, // true
                0x0800_0002, // symbol "b\0"
                0x0000_0062,
                0x8200_0001, // array, END, 1 entry
                0x8400_0020, // number, END, 32 bits
                0x0000_002a,
                0x0000_0000,
            ]),
            xml: "<dict ID=\"0\"><key>a</key><true/><key>b</key><array ID=\"1\"><integer size=\"32\" ID=\"2\">0x2a</integer></array></dict>\0",
            typed: "{\"a\"=true,\"b\"=[n32:0x2a]}",
        },
        Vector {
            id: "hand-string-data-empty-set",
            binary: words(&[
                0x0000_00d3,
                0x8100_0004, // dict, END, 4 pairs
                0x0800_0002,
                0x0000_0073, // "s"
                0x0900_0002,
                0x0000_6968, // string "hi", padded
                0x0800_0002,
                0x0000_0064, // "d"
                0x0a00_0003,
                0x0003_0201, // data 01 02 03, padded
                0x0800_0002,
                0x0000_0065, // "e"
                0x0200_0000, // empty array
                0x0800_0002,
                0x0000_0074, // "t"
                0x8300_0002, // set, END, 2 members
                0x0400_0008, // number, 8 bits
                0x0000_0001,
                0x0000_0000,
                0x8b00_0000, // false, END (ends the set and the dict)
            ]),
            xml: "<dict ID=\"0\"><key>s</key><string ID=\"1\">hi</string><key>d</key><data ID=\"2\">AQID</data><key>e</key><array ID=\"3\"></array><key>t</key><set ID=\"4\"><integer size=\"8\" ID=\"5\">0x1</integer><false/></set></dict>\0",
            typed: "{\"s\"=\"hi\",\"d\"=<010203>,\"e\"=[],\"t\"=set[n8:0x1,false]}",
        },
        Vector {
            id: "hand-repeated-symbol-reference",
            binary: words(&[
                0x0000_00d3,
                0x8100_0001, // dict, END, 1 pair
                0x0800_0002,
                0x0000_006b, // "k" (object 1)
                0x8100_0001, // dict, END, 1 pair (object 2)
                0x0c00_0001, // reference to object 1: the same OSSymbol
                0x8a00_0001, // data, END, 1 byte
                0x0000_0001,
            ]),
            xml: "<dict ID=\"0\"><key>k</key><dict ID=\"1\"><key>k</key><data ID=\"2\">AQ==</data></dict></dict>\0",
            typed: "{\"k\"={\"k\"=<01>}}",
        },
        Vector {
            id: "hand-shared-value-reference",
            binary: words(&[
                0x0000_00d3,
                0x8200_0003, // array, END, 3 entries
                0x0900_0005, // string "hello" (object 1)
                0x6c6c_6568,
                0x0000_006f,
                0x0b00_0001, // true (object 2)
                0x8c00_0001, // reference to object 1, END
            ]),
            xml: "<array ID=\"0\"><string ID=\"1\">hello</string><true/><reference IDREF=\"1\"/></array>\0",
            typed: "[\"hello\",true,\"hello\"]",
        },
        Vector {
            id: "hand-scalar-root-number64",
            binary: words(&[0x0000_00d3, 0x8400_0040, 0x89ab_cdef, 0x0123_4567]),
            xml: "<integer size=\"64\" ID=\"0\">0x123456789abcdef</integer>\0",
            typed: "n64:0x123456789abcdef",
        },
        Vector {
            id: "hand-escapes",
            binary: words(&[
                0x0000_00d3,
                0x8100_0001,
                0x0800_0004, // symbol "<&>\0"
                0x003e_263c,
                0x8900_0003, // string "a<b", END
                0x0062_3c61,
            ]),
            xml: "<dict ID=\"0\"><key>&lt;&amp;&gt;</key><string ID=\"1\">a&lt;b</string></dict>\0",
            typed: "{\"<&>\"=\"a<b\"}",
        },
    ]
}
