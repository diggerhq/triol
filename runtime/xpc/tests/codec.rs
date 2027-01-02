//! The `@XPC` codec on its own: round trips, rejected inputs, and robustness.
use tirol_mig::wire::*;
use tirol_xpc::codec::{decode, encode, DecodeErr, EncodeErr, InPorts};
use tirol_xpc::object::Dict;
use tirol_xpc::unsupported;
use tirol_xpc::wire::*;
use tirol_xpc::Object;

fn all_types() -> Dict {
    let inner = Dict::new()
        .with(b"k", Object::string(b"v"))
        .with(b"empty", Object::Array(vec![]));
    Dict::new()
        .with(b"null", Object::Null)
        .with(b"t", Object::Bool(true))
        .with(b"f", Object::Bool(false))
        .with(b"i", Object::Int64(-2))
        .with(b"u", Object::Uint64(u64::MAX))
        .with(b"d", Object::double(1.5))
        .with(b"date", Object::Date(1_700_000_000_000_000_000))
        .with(b"data", Object::Data(vec![0xde, 0xad, 0xbe]))
        .with(b"empty_data", Object::Data(vec![]))
        .with(b"s", Object::string(b"abc"))
        .with(b"s4", Object::string(b"abcd"))
        .with(b"uuid", Object::Uuid([7; 16]))
        .with(
            b"arr",
            Object::Array(vec![Object::Int64(1), Object::Dictionary(inner)]),
        )
}

fn ports(list: &[(u32, u8)]) -> InPorts {
    let mut p = InPorts::default();
    for &(n, t) in list {
        assert!(p.push(n, t));
    }
    p
}

#[test]
fn round_trip_every_inline_type() {
    let d = all_types();
    let (b, out) = encode(&d).unwrap();
    assert!(out.is_empty());
    assert_eq!(b.len() % 4, 0);
    assert_eq!(&b[..4], b"CPX@");
    let (back, left) = decode(&b, InPorts::default());
    assert_eq!(back.unwrap(), d);
    assert!(left.untaken().is_empty());
}

#[test]
fn port_objects_take_rights_in_order() {
    let d = Dict::new()
        .with(b"fd", Object::Fd(0x103))
        .with(b"port", Object::MachSend(0x0));
    // Two COPY_SEND rights in one message need an OOL port array: not on F04.
    let d2 = d.clone().with(b"port", Object::MachSend(0x207));
    assert_eq!(
        encode(&d2).unwrap_err(),
        EncodeErr::Unsupported("xpc_ool_ports")
    );
    let d1 = Dict::new().with(b"fd", Object::Fd(0x103));
    let (b, out) = encode(&d1).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].name, out[0].disp), (0x103, COPY_SEND));
    // Received, the right has the receiver's name; an extra right stays untaken.
    let (back, left) = decode(&b, ports(&[(0x305, PORT_SEND), (0x409, PORT_SEND)]));
    assert_eq!(back.unwrap(), Dict::new().with(b"fd", Object::Fd(0x305)));
    assert_eq!(left.untaken(), vec![(0x409, PORT_SEND)]);
    // Missing right: the message is refused and nothing is taken silently.
    let (r, _) = decode(&b, InPorts::default());
    assert_eq!(r.unwrap_err(), DecodeErr::MissingPort);
    let _ = d;
}

#[test]
fn keys_replace_and_refuse_nul() {
    let mut d = Dict::new();
    assert!(d.set(b"a", Object::Int64(1)));
    assert!(d.set(b"a", Object::Int64(2)));
    assert_eq!(d.len(), 1);
    assert!(!d.set(b"a\0b", Object::Null));
    let bad = Dict::new().with(b"s", Object::String(b"x\0y".to_vec()));
    assert_eq!(encode(&bad).unwrap_err(), EncodeErr::Nul);
}

#[test]
fn oversized_data_is_unsupported_not_truncated() {
    let d = Dict::new().with(b"big", Object::Data(vec![0; DATA_INLINE_MAX + 1]));
    assert_eq!(
        encode(&d).unwrap_err(),
        EncodeErr::Unsupported("xpc_data_ool")
    );
    let d = Dict::new().with(b"max", Object::Data(vec![1; DATA_INLINE_MAX]));
    let (b, _) = encode(&d).unwrap();
    assert_eq!(decode(&b, InPorts::default()).0.unwrap(), d);
}

fn le(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn err(b: &[u8]) -> DecodeErr {
    decode(b, InPorts::default()).0.unwrap_err()
}

#[test]
fn rejects_malformed() {
    assert_eq!(err(&[]), DecodeErr::Truncated);
    assert_eq!(err(&le(&[0x1234, VERSION])), DecodeErr::BadMagic(0x1234));
    assert_eq!(err(&le(&[MAGIC, 4])), DecodeErr::BadVersion(4));
    assert_eq!(
        err(&le(&[MAGIC, VERSION, T_INT64, 0])),
        DecodeErr::Truncated
    );
    assert_eq!(
        err(&le(&[MAGIC, VERSION, T_NULL])),
        DecodeErr::NotDictionary
    );
    assert_eq!(
        err(&le(&[MAGIC, VERSION, 0x1234])),
        DecodeErr::BadType(0x1234)
    );
    // Dict claiming more content than there is.
    assert_eq!(
        err(&le(&[MAGIC, VERSION, T_DICT, 400, 0])),
        DecodeErr::Truncated
    );
    // Dict whose length disagrees with its entries.
    assert_eq!(
        err(&le(&[MAGIC, VERSION, T_DICT, 8, 0, 0])),
        DecodeErr::BadLength
    );
    // Count larger than the content can hold.
    assert_eq!(
        err(&le(&[MAGIC, VERSION, T_DICT, 4, 1000])),
        DecodeErr::BadLength
    );
    // Key with no NUL.
    let mut b = le(&[MAGIC, VERSION, T_DICT, 8, 1]);
    b.extend_from_slice(b"abcd");
    assert_eq!(err(&b), DecodeErr::NotTerminated);
    // String whose declared length disagrees with its bytes.
    let mut b = le(&[MAGIC, VERSION, T_DICT, 20, 1]);
    b.extend_from_slice(b"k\0\0\0");
    b.extend_from_slice(&le(&[T_STRING, 9]));
    b.extend_from_slice(b"ab\0\0");
    assert_eq!(err(&b), DecodeErr::BadLength);
}

#[test]
fn unsupported_types_are_named() {
    for (t, name) in [
        (T_POINTER, "xpc_pointer"),
        (T_SHMEM, "xpc_shmem"),
        (T_ERROR, "xpc_error_object"),
        (T_CONNECTION, "xpc_connection_object"),
        (T_MACH_RECV, "xpc_mach_recv"),
        (T_FILE_TRANSFER, "xpc_serial_type"),
    ] {
        let mut b = le(&[MAGIC, VERSION, T_DICT, 12, 1]);
        b.extend_from_slice(b"k\0\0\0");
        b.extend_from_slice(&le(&[t, 0, 0, 0]));
        assert_eq!(err(&b), DecodeErr::Unsupported(name), "type {t:#x}");
        assert!(unsupported::RUNTIME.contains(&name));
    }
}

#[test]
fn deep_but_bounded_nesting_decodes() {
    let mut o = Object::Null;
    for _ in 0..MAX_DEPTH {
        o = Object::Array(vec![o]);
    }
    let d = Dict::new().with(b"x", o);
    let (b, _) = encode(&d).unwrap();
    // Root dict is depth 0, so MAX_DEPTH arrays put the Null at MAX_DEPTH + 1.
    assert_eq!(
        decode(&b, InPorts::default()).0.unwrap_err(),
        DecodeErr::TooDeep
    );
    let Some(Object::Array(a)) = d.get(b"x") else {
        unreachable!()
    };
    let d = Dict::new().with(b"x", a[0].clone());
    let (b, _) = encode(&d).unwrap();
    assert_eq!(decode(&b, InPorts::default()).0.unwrap(), d);
}

/// xorshift, fixed seed: deterministic.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn mutated_payloads_never_panic_and_never_leak_ports() {
    let d = all_types().with(b"fd", Object::Fd(1));
    let (good, _) = encode(&d).unwrap();
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut ok = 0;
    for i in 0..20_000 {
        let mut b = good.clone();
        let n = 1 + (r.next() % 4) as usize;
        for _ in 0..n {
            let at = (r.next() as usize) % b.len();
            b[at] = r.next() as u8;
        }
        if i % 7 == 0 {
            b.truncate((r.next() as usize) % b.len());
        }
        let (res, left) = decode(&b, ports(&[(0x505, PORT_SEND)]));
        // Either the right went to an object or it is reported back for release.
        let taken = res.as_ref().map(|x| {
            let mut v = vec![];
            for (_, o) in &x.entries {
                o.ports(&mut v);
            }
            v.len()
        });
        match taken {
            Ok(t) => {
                ok += 1;
                assert_eq!(t + left.untaken().len(), 1);
            }
            Err(_) => assert_eq!(left.all().len(), 1),
        }
    }
    assert!(ok > 0);
}

#[test]
fn unsupported_names_follow_t0_rule() {
    for n in unsupported::ENTRY_POINTS.iter().chain(unsupported::RUNTIME) {
        assert!(unsupported::valid_name(n), "{n}");
    }
    assert!(!unsupported::valid_name("Bad-Name"));
    assert!(!unsupported::valid_name(""));
}
