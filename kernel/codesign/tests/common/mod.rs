//! Test-only Mach-O builder and ad-hoc signer (original code). Writes a thin arm64 Mach-O
//! with __TEXT, __LINKEDIT and LC_CODE_SIGNATURE, then an embedded signature.
#![allow(dead_code)]

use tirol_codesign::sha::HashType;

pub struct Spec {
    pub text_pages: usize,
    pub hashes: Vec<HashType>,
    pub cd_flags: u32,
    pub version: u32,
    pub page_shift: u8,
    pub ident: &'static str,
    pub team: Option<&'static str>,
    pub xml: Option<Vec<u8>>,
    pub der: Option<Vec<u8>>,
    pub requirements: bool,
    pub cms: Option<Vec<u8>>,
    pub exec_seg_flags: u64,
    /// __LINKEDIT bytes before the signature; they are hashed (as ld64 does), so the
    /// code limit is not page-aligned.
    pub pad: usize,
}

impl Default for Spec {
    fn default() -> Spec {
        Spec {
            text_pages: 1,
            hashes: vec![HashType::Sha256],
            cd_flags: 0x2,
            version: 0x20400,
            page_shift: 12,
            ident: "org.tirol.k08",
            team: None,
            xml: None,
            der: None,
            requirements: true,
            cms: Some(vec![]),
            exec_seg_flags: 1,
            pad: 0,
        }
    }
}

pub const TEXT: usize = 0x4000;

fn be(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn le(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn le64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}

pub fn wrap(magic: u32, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    be(&mut v, magic);
    be(&mut v, 8 + payload.len() as u32);
    v.extend_from_slice(payload);
    v
}

pub const XML_ENT: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>get-task-allow</key>\n\t<true/>\n\t<key>org.tirol.list</key>\n\t<array>\n\t\t<string>a</string>\n\t\t<string>b</string>\n\t</array>\n\t<key>org.tirol.name</key>\n\t<string>k08</string>\n</dict>\n</plist>\n";

fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    let n = body.len();
    if n < 0x80 {
        v.push(n as u8);
    } else if n < 0x100 {
        v.extend_from_slice(&[0x81, n as u8]);
    } else {
        v.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]);
    }
    v.extend_from_slice(body);
    v
}

fn der_entry(key: &str, value: Vec<u8>) -> Vec<u8> {
    let mut b = der_tlv(0x0c, key.as_bytes());
    b.extend(value);
    der_tlv(0x30, &b)
}

/// The same entitlements as `XML_ENT`, in the `[APPLICATION 16]` DER form.
pub fn der_ent() -> Vec<u8> {
    let mut dict = Vec::new();
    dict.extend(der_entry("get-task-allow", der_tlv(0x01, &[0xff])));
    let mut arr = der_tlv(0x0c, b"a");
    arr.extend(der_tlv(0x0c, b"b"));
    dict.extend(der_entry("org.tirol.list", der_tlv(0x30, &arr)));
    dict.extend(der_entry("org.tirol.name", der_tlv(0x0c, b"k08")));
    let mut body = der_tlv(0x02, &[1]);
    body.extend(der_tlv(0xb0, &dict));
    der_tlv(0x70, &body)
}

fn text_bytes(n: usize) -> Vec<u8> {
    // Distinct content per 4 KiB page: a page index pattern, with an arm64 `ret` at 0x1000.
    let mut t = vec![0u8; n];
    for (i, b) in t.iter_mut().enumerate() {
        *b = ((i / 4096) as u8).wrapping_mul(31) ^ (i as u8);
    }
    t[0x1000..0x1004].copy_from_slice(&0xd65f03c0u32.to_le_bytes());
    t
}

fn code_directory(s: &Spec, ht: HashType, code: &[u8], specials: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let hs = ht.size();
    let ps = if s.page_shift == 0 {
        code.len()
    } else {
        1usize << s.page_shift
    };
    let n_code = if code.is_empty() {
        0
    } else {
        code.len().div_ceil(ps)
    };
    let n_special = specials.iter().map(|(n, _)| *n).max().unwrap_or(0);
    let header = match s.version {
        v if v >= 0x20400 => 88,
        v if v >= 0x20300 => 64,
        v if v >= 0x20200 => 52,
        v if v >= 0x20100 => 48,
        _ => 44,
    };
    let ident_off = header;
    let team_off = ident_off + s.ident.len() + 1;
    let hash_off = team_off + s.team.map(|t| t.len() + 1).unwrap_or(0) + n_special as usize * hs;
    let len = hash_off + n_code * hs;
    let mut v = Vec::new();
    be(&mut v, 0xfade0c02);
    be(&mut v, len as u32);
    be(&mut v, s.version);
    be(&mut v, s.cd_flags);
    be(&mut v, hash_off as u32);
    be(&mut v, ident_off as u32);
    be(&mut v, n_special);
    be(&mut v, n_code as u32);
    be(&mut v, code.len() as u32);
    v.extend_from_slice(&[hs as u8, ht.raw(), 0, s.page_shift]);
    be(&mut v, 0); // spare2
    if header >= 48 {
        be(&mut v, 0); // scatter
    }
    if header >= 52 {
        be(&mut v, if s.team.is_some() { team_off as u32 } else { 0 });
    }
    if header >= 64 {
        be(&mut v, 0); // spare3
        v.extend_from_slice(&0u64.to_be_bytes());
    }
    if header >= 88 {
        v.extend_from_slice(&0u64.to_be_bytes());
        v.extend_from_slice(&(TEXT as u64).to_be_bytes());
        v.extend_from_slice(&s.exec_seg_flags.to_be_bytes());
    }
    assert_eq!(v.len(), header);
    v.extend_from_slice(s.ident.as_bytes());
    v.push(0);
    if let Some(t) = s.team {
        v.extend_from_slice(t.as_bytes());
        v.push(0);
    }
    for k in (1..=n_special).rev() {
        match specials.iter().find(|(n, _)| *n == k) {
            Some((_, blob)) => v.extend_from_slice(ht.digest(blob).as_bytes()),
            None => v.extend(std::iter::repeat_n(0, hs)),
        }
    }
    for c in code.chunks(ps.max(1)) {
        v.extend_from_slice(ht.digest(c).as_bytes());
    }
    assert_eq!(v.len(), len);
    v
}

fn superblob(blobs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut v = Vec::new();
    let head = 12 + 8 * blobs.len();
    let total = head + blobs.iter().map(|(_, b)| b.len()).sum::<usize>();
    be(&mut v, 0xfade0cc0);
    be(&mut v, total as u32);
    be(&mut v, blobs.len() as u32);
    let mut off = head;
    for (slot, b) in blobs {
        be(&mut v, *slot);
        be(&mut v, off as u32);
        off += b.len();
    }
    for (_, b) in blobs {
        v.extend_from_slice(b);
    }
    v
}

fn header(text_size: usize, sig_off: usize, sig_size: usize) -> Vec<u8> {
    let link_size = sig_off - text_size + sig_size;
    let mut h = Vec::new();
    le(&mut h, 0xfeedfacf);
    le(&mut h, 0x0100000c);
    le(&mut h, 0);
    le(&mut h, 2); // MH_EXECUTE
    le(&mut h, 3);
    le(&mut h, 72 + 72 + 16);
    le(&mut h, 0);
    le(&mut h, 0);
    for (name, vmaddr, off, size, prot) in [
        ("__TEXT", 0x1_0000_0000u64, 0usize, text_size, 5u32),
        (
            "__LINKEDIT",
            0x1_0000_0000 + text_size as u64,
            text_size,
            link_size,
            1,
        ),
    ] {
        le(&mut h, 0x19);
        le(&mut h, 72);
        let mut n = [0u8; 16];
        n[..name.len()].copy_from_slice(name.as_bytes());
        h.extend_from_slice(&n);
        le64(&mut h, vmaddr);
        le64(&mut h, (size as u64).next_multiple_of(0x4000));
        le64(&mut h, off as u64);
        le64(&mut h, size as u64);
        le(&mut h, prot);
        le(&mut h, prot);
        le(&mut h, 0);
        le(&mut h, 0);
    }
    le(&mut h, 0x1d);
    le(&mut h, 16);
    le(&mut h, sig_off as u32);
    le(&mut h, sig_size as u32);
    h
}

/// Builds and signs a Mach-O per `s`.
pub fn build(s: &Spec) -> Vec<u8> {
    build_payload(s, &[])
}

pub fn build_payload(s: &Spec, payload: &[u8]) -> Vec<u8> {
    let text_size = TEXT * s.text_pages;
    let mut specials: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
    if s.requirements {
        let r = {
            let mut v = Vec::new();
            be(&mut v, 0);
            v
        }; // empty requirement set
        let b = wrap(0xfade0c01, &r);
        specials.push((2, b.clone()));
        extra.push((2, b));
    }
    if let Some(x) = &s.xml {
        let b = wrap(0xfade7171, x);
        specials.push((5, b.clone()));
        extra.push((5, b));
    }
    if let Some(d) = &s.der {
        let b = wrap(0xfade7172, d);
        specials.push((7, b.clone()));
        extra.push((7, b));
    }
    // Two passes: sizes do not depend on hash values.
    let sign = |code: &[u8]| {
        let mut blobs = Vec::new();
        for (i, ht) in s.hashes.iter().enumerate() {
            let slot = if i == 0 { 0 } else { 0x1000 + i as u32 - 1 };
            blobs.push((slot, code_directory(s, *ht, code, &specials)));
        }
        blobs.extend(extra.iter().cloned());
        if let Some(c) = &s.cms {
            blobs.push((0x10000, wrap(0xfade0b01, c)));
        }
        superblob(&blobs)
    };
    let code = text_size + s.pad;
    let sig_size = sign(&vec![0u8; code]).len();
    let mut file = header(text_size, code, sig_size);
    file.resize(code, 0);
    let t = text_bytes(code);
    let hlen = 32 + 72 + 72 + 16;
    file[hlen..].copy_from_slice(&t[hlen..]);
    if !payload.is_empty() {
        file[16..20].copy_from_slice(&4u32.to_le_bytes());
        file[20..24].copy_from_slice(&184u32.to_le_bytes());
        let mut main = Vec::new();
        le(&mut main, 0x80000028);
        le(&mut main, 24);
        le64(&mut main, 0x400);
        le64(&mut main, 0);
        file[hlen..hlen + 24].copy_from_slice(&main);
        file[0x400..0x400 + payload.len()].copy_from_slice(payload);
    }
    let sig = sign(&file);
    assert_eq!(sig.len(), sig_size);
    file.extend_from_slice(&sig);
    file
}

pub fn adhoc() -> Vec<u8> {
    build(&Spec::default())
}

/// Finds a blob by magic inside the file's superblob: (absolute offset, length).
pub fn find_blob(file: &[u8], magic: u32) -> (usize, usize) {
    let m = magic.to_be_bytes();
    let at = file.windows(4).rposition(|w| w == m).expect("blob");
    let len = u32::from_be_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
    (at, len)
}
