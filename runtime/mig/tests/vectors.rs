//! Wire vectors for L04's client stubs and any independent reader: exact bytes of each
//! request as a client sends it and each reply as the server builds it, with fixed names.
//! Regenerate only on purpose: `TIROL_WRITE_VECTOR=1 cargo test --test vectors`.
use tirol_mig::bootstrap::{self, Server};
use tirol_mig::wire::*;

const BP: u32 = 0x0000_0203;
const REPLY: u32 = 0x0000_0307;
const SVC: u32 = 0x0000_0403;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The request as the server receives it (kernel-rewritten header, trailer).
fn as_received(req: &[u8]) -> Vec<u8> {
    let mut b = req.to_vec();
    let bits = u32::from(PORT_SEND_ONCE) | (u32::from(PORT_SEND) << 8);
    b[0..4].copy_from_slice(&bits.to_le_bytes());
    b[8..12].copy_from_slice(&REPLY.to_le_bytes());
    b[12..16].copy_from_slice(&BP.to_le_bytes());
    b.extend_from_slice(&[0, 0, 0, 0, 8, 0, 0, 0]);
    b
}

#[test]
fn wire_vectors() {
    let mut s = Server::new(BP);
    s.declare(b"org.tirol.echo", SVC).unwrap();
    let mut rows = vec![];
    let mut row = |name: &str, b: &[u8]| {
        rows.push(format!(
            "    {{\"name\": \"{name}\", \"len\": {}, \"hex\": \"{}\"}}",
            b.len(),
            hex(b)
        ))
    };
    let mut q = [0u8; MAX_MSG];
    let mut out = [0u8; MAX_MSG];

    let n = bootstrap::encode_check_in(&mut q, BP, REPLY, b"org.tirol.echo").unwrap();
    assert_eq!(n, CHECK_IN2_REQ);
    row("check_in2.request", &q[..n]);
    let o = s.handle(&as_received(&q[..n]), &mut out);
    assert_eq!(o.reply, CHECK_IN2_REP);
    row("check_in2.reply", &out[..o.reply]);

    let n = bootstrap::encode_look_up(&mut q, BP, REPLY, b"org.tirol.echo", 0, [0; 16], 0).unwrap();
    assert_eq!(n, LOOK_UP2_REQ);
    row("look_up2.request", &q[..n]);
    let o = s.handle(&as_received(&q[..n]), &mut out);
    assert_eq!(o.reply, LOOK_UP2_REP);
    row("look_up2.reply", &out[..o.reply]);

    let n = bootstrap::encode_look_up(&mut q, BP, REPLY, b"org.tirol.none", 0, [0; 16], 0).unwrap();
    let o = s.handle(&as_received(&q[..n]), &mut out);
    assert_eq!(o.reply, ERROR_REPLY_SIZE);
    row("look_up2.reply.unknown_service", &out[..o.reply]);

    let mut b = as_received(&q[..n]);
    b[20..24].copy_from_slice(&499u32.to_le_bytes());
    let o = s.handle(&b, &mut out);
    row("bad_id.reply", &out[..o.reply]);

    let json = format!(
        "{{\n  \"v\": 0,\n  \"ticket\": \"F05\",\n  \"names\": {{\"bootstrap\": \"{BP:08x}\", \"reply\": \"{REPLY:08x}\", \"service\": \"{SVC:08x}\"}},\n  \"note\": \"requests as the client sends them; replies as the server builds them (before the kernel rewrites names)\",\n  \"messages\": [\n{}\n  ]\n}}\n",
        rows.join(",\n")
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::write(path, &json).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        json,
        "vectors/v0.json differs"
    );
}
