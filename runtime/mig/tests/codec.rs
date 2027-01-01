//! Pure codec and handler checks that the trap layer cannot reach.
use tirol_mig::bootstrap::{self, Server};
use tirol_mig::codec::*;
use tirol_mig::wire::*;

const BP: u32 = 0x103;
const REPLY: u32 = 0x207;

/// A request as the server would receive it: header as the kernel writes it on
/// receive, body, then a format-0 trailer.
fn received(mut req: Vec<u8>, local_ty: u8, local: u32) -> Vec<u8> {
    let bits = u32::from(PORT_SEND_ONCE) | (u32::from(local_ty) << 8);
    req[0..4].copy_from_slice(&bits.to_le_bytes());
    req[8..12].copy_from_slice(&REPLY.to_le_bytes());
    req[12..16].copy_from_slice(&local.to_le_bytes());
    req.extend_from_slice(&[0, 0, 0, 0, 8, 0, 0, 0]);
    req
}

fn look_up_req(name: &[u8]) -> Vec<u8> {
    let mut b = [0u8; MAX_MSG];
    let n = bootstrap::encode_look_up(&mut b, 1, 2, name, 0, [0; 16], 0).unwrap();
    b[..n].to_vec()
}

fn server() -> Server {
    let mut s = Server::new(BP);
    s.declare(b"svc", 0x303).unwrap();
    s
}

fn ret_code(out: &[u8]) -> i32 {
    i32::from_le_bytes(out[32..36].try_into().unwrap())
}

#[test]
fn success_reply_layout() {
    let s = server();
    let mut out = [0u8; MAX_MSG];
    let o = s.handle(&received(look_up_req(b"svc"), PORT_SEND, BP), &mut out);
    assert_eq!(o.reply, LOOK_UP2_REP);
    assert_eq!(o.commit, Commit::LookUp(0));
    let rb = [&out[..o.reply], &[0, 0, 0, 0, 8, 0, 0, 0][..]].concat();
    let r = Request::parse(&rb);
    assert!(r.ok && r.complex);
    assert_eq!(r.id, LOOK_UP2 + REPLY_ID_DELTA);
    assert_eq!(
        r.reply,
        Carried {
            name: REPLY,
            ty: MOVE_SEND_ONCE
        }
    );
    assert_eq!(
        r.desc[0],
        Carried {
            name: 0x303,
            ty: COPY_SEND
        }
    );
}

#[test]
fn rights_checked_before_acting() {
    let s = server();
    let mut out = [0u8; MAX_MSG];
    // Arrived on some other port.
    let o = s.handle(
        &received(look_up_req(b"svc"), PORT_SEND, BP + 0x100),
        &mut out,
    );
    assert_eq!(
        (o.commit, ret_code(&out)),
        (Commit::None, MIG_BAD_ARGUMENTS)
    );
    // Arrived over a send-once right instead of a send right.
    let o = s.handle(&received(look_up_req(b"svc"), PORT_SEND_ONCE, BP), &mut out);
    assert_eq!(
        (o.commit, ret_code(&out)),
        (Commit::None, MIG_BAD_ARGUMENTS)
    );
    // Reply field holds a receive right: nothing can be sent back, the right is released.
    let mut b = received(look_up_req(b"svc"), PORT_SEND, BP);
    b[0] = PORT_RECEIVE;
    let o = s.handle(&b, &mut out);
    assert_eq!(o.reply, 0);
    assert_eq!(
        o.release.as_slice(),
        &[Carried {
            name: REPLY,
            ty: PORT_RECEIVE
        }]
    );
}

#[test]
fn parse_never_panics_and_always_lists_rights() {
    let s = server();
    let base = received(look_up_req(b"svc"), PORT_SEND, BP);
    let mut out = [0u8; MAX_MSG];
    // Every prefix length and every single-byte corruption of the header and first body
    // bytes: handle must not panic and must account for the reply right.
    for len in 0..=base.len() {
        let o = s.handle(&base[..len], &mut out);
        assert!(o.reply == 0 || o.reply <= MAX_MSG);
    }
    for i in 0..64 {
        for v in [0u8, 1, 0x7f, 0x80, 0xff] {
            let mut b = base.clone();
            b[i] = v;
            let o = s.handle(&b, &mut out);
            let r = Request::parse(&b);
            if o.reply == 0 {
                assert_eq!(o.release.as_slice(), r.rights().as_slice());
            } else {
                assert_eq!(o.release.as_slice(), r.desc_rights().as_slice());
                assert!(r.can_reply());
            }
        }
    }
}

#[test]
fn client_rejects_wrong_replies_and_releases_rights() {
    let s = server();
    let mut out = [0u8; MAX_MSG];
    let o = s.handle(&received(look_up_req(b"svc"), PORT_SEND, BP), &mut out);
    // As received by the client: reply field empty, one send right descriptor.
    let mut r = out[..o.reply].to_vec();
    r[0..4].copy_from_slice(&BITS_COMPLEX.to_le_bytes());
    r[8..12].copy_from_slice(&0u32.to_le_bytes());
    r[12..16].copy_from_slice(&REPLY.to_le_bytes());
    r[HEADER_SIZE + 4 + 8..HEADER_SIZE + 4 + 12]
        .copy_from_slice(&(u32::from(PORT_SEND) << 16).to_le_bytes());
    r.extend_from_slice(&[0, 0, 0, 0, 8, 0, 0, 0]);
    let send = Carried {
        name: 0x303,
        ty: PORT_SEND,
    };
    let (ok, rel) = parse_reply(&r, LOOK_UP2, PORT_SEND, 0);
    assert_eq!((ok, rel.n), (Ok(Reply::Port(send)), 0));
    // Wrong id.
    let (e, rel) = parse_reply(&r, CHECK_IN2, PORT_SEND, 0);
    assert_eq!((e, rel.as_slice()), (Err(MIG_REPLY_MISMATCH), &[send][..]));
    // Wrong right type (a receive right where a send right was promised).
    let (e, rel) = parse_reply(&r, LOOK_UP2, PORT_RECEIVE, 0);
    assert_eq!((e, rel.as_slice()), (Err(MIG_TYPE_ERROR), &[send][..]));
    // Error reply with RetCode 0 is malformed.
    let mut e0 = vec![0u8; ERROR_REPLY_SIZE];
    e0[4..8].copy_from_slice(&(ERROR_REPLY_SIZE as u32).to_le_bytes());
    e0[20..24].copy_from_slice(&((LOOK_UP2 + 100) as u32).to_le_bytes());
    e0[24..32].copy_from_slice(&NDR);
    e0.extend_from_slice(&[0, 0, 0, 0, 8, 0, 0, 0]);
    assert_eq!(
        parse_reply(&e0, LOOK_UP2, PORT_SEND, 0).0,
        Err(MIG_TYPE_ERROR)
    );
    e0[32..36].copy_from_slice(&(BOOTSTRAP_UNKNOWN_SERVICE as u32).to_le_bytes());
    assert_eq!(
        parse_reply(&e0, LOOK_UP2, PORT_SEND, 0).0,
        Ok(Reply::Error(BOOTSTRAP_UNKNOWN_SERVICE))
    );
}

#[test]
fn names_and_table_are_bounded() {
    let mut s = Server::new(BP);
    assert_eq!(s.declare(b"", 1), Err(MIG_BAD_ARGUMENTS));
    assert_eq!(s.declare(&[b'a'; NAME_LEN], 1), Err(MIG_BAD_ARGUMENTS));
    assert_eq!(s.declare(b"a\0b", 1), Err(MIG_BAD_ARGUMENTS));
    assert!(s.declare(&[b'a'; NAME_LEN - 1], 1).is_ok());
    assert_eq!(
        s.declare(&[b'a'; NAME_LEN - 1], 2),
        Err(BOOTSTRAP_SERVICE_ACTIVE)
    );
    for i in 1..bootstrap::MAX_SERVICES {
        s.declare(&[b'b', i as u8], 10 + i as u32).unwrap();
    }
    assert_eq!(s.declare(b"full", 99), Err(BOOTSTRAP_NO_MEMORY));
    let mut b = [0u8; MAX_MSG];
    assert_eq!(
        bootstrap::encode_look_up(&mut b, 1, 2, &[b'a'; NAME_LEN], 0, [0; 16], 0),
        None
    );
}

/// msgh_size must be a multiple of 4 (the kernel enforces this; the codec must too).
#[test]
fn unaligned_size_is_not_framed() {
    let mut q = [0u8; MAX_MSG];
    let n = bootstrap::encode_check_in(&mut q, 0x203, 0x307, b"org.tirol.echo").unwrap();
    let mut b = q[..n].to_vec();
    b.extend_from_slice(&[0; 8]);
    assert!(Request::parse(&b).ok);
    b[4..8].copy_from_slice(&((n - 2) as u32).to_le_bytes());
    assert!(!Request::parse(&b).ok);
}
