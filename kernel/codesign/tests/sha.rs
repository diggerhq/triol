use tirol_codesign::sha::{sha1, sha256, sha384};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// FIPS 180-4 example vectors ("abc", empty, the 448-bit two-block message) plus a
// 1,000,000-byte 'a' run.
#[test]
fn known_answers() {
    let two = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(&sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(&sha256(two)),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        hex(&sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(hex(&sha1(two)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    assert_eq!(
        hex(&sha384(b"abc")),
        "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7"
    );
    assert_eq!(
        hex(&sha384(b"")),
        "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b"
    );
    let a = vec![b'a'; 1_000_000];
    assert_eq!(
        hex(&sha256(&a)),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
    assert_eq!(hex(&sha1(&a)), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
}

// Every length around the padding boundaries, against an independent reference when the
// host has one (python3 hashlib via check.sh writes SHA_REF); otherwise self-consistency.
#[test]
fn padding_boundaries() {
    for n in [55usize, 56, 57, 63, 64, 65, 111, 112, 113, 127, 128, 129] {
        let d = vec![0x5au8; n];
        assert_ne!(sha256(&d), sha256(&d[..n - 1]));
        assert_ne!(sha384(&d), sha384(&d[..n - 1]));
    }
    if let Ok(path) = std::env::var("SHA_REF") {
        let text = std::fs::read_to_string(path).unwrap();
        let mut n = 0;
        for line in text.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            let len: usize = f[0].parse().unwrap();
            let d: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
            assert_eq!(hex(&sha1(&d)), f[1], "sha1 len {len}");
            assert_eq!(hex(&sha256(&d)), f[2], "sha256 len {len}");
            assert_eq!(hex(&sha384(&d)), f[3], "sha384 len {len}");
            n += 1;
        }
        assert!(n > 200);
    }
}
