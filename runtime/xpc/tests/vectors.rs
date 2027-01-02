//! Wire vectors: exact bytes of the messages this layer sends, with fixed names, pinned
//! in vectors/v0.json and re-derived by an independent model (vectors/model.py).
//! Regenerate only on purpose: `TIROL_WRITE_VECTOR=1 cargo test --test vectors`.
use tirol_mig::wire::*;
use tirol_xpc::codec::{encode, Encoder};
use tirol_xpc::msg::frame;
use tirol_xpc::object::Dict;
use tirol_xpc::wire::*;
use tirol_xpc::Object;

const SVC: u32 = 0x0000_0103;
const REPLY: u32 = 0x0000_0207;
const A: u32 = 0x0000_040f;
const B: u32 = 0x0000_0513;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn msg(remote: u32, rd: u8, local: u32, ld: u8, id: i32, d: &Dict) -> Vec<u8> {
    let (p, ports) = encode(d).unwrap();
    frame(remote, rd, local, ld, id, &p, &ports)
}

#[test]
fn wire_vectors() {
    let mut rows = vec![];
    let mut row = |name: &str, b: &[u8]| {
        rows.push(format!(
            "    {{\"name\": \"{name}\", \"len\": {}, \"hex\": \"{}\"}}",
            b.len(),
            hex(b)
        ))
    };
    let mut e = Encoder::bare();
    e.port(A, MOVE_RECEIVE);
    e.port(B, MAKE_SEND);
    row(
        "checkin",
        &frame(SVC, COPY_SEND, 0, 0, ID_CHECKIN, &[], &e.ports().unwrap()),
    );
    let req = Dict::new()
        .with(b"n", Object::Int64(41))
        .with(b"s", Object::string(b"hello"))
        .with(b"data", Object::Data(vec![1, 2, 3, 4, 5]));
    row(
        "request_with_reply",
        &msg(SVC, COPY_SEND, REPLY, MAKE_SEND_ONCE, ID_MESSAGE, &req),
    );
    let rep = Dict::new()
        .with(b"seen", Object::Bool(true))
        .with(b"n", Object::Int64(42));
    row(
        "reply",
        &msg(REPLY, MOVE_SEND_ONCE, 0, 0, ID_ASYNC_REPLY, &rep),
    );
    row(
        "fd",
        &msg(
            SVC,
            COPY_SEND,
            0,
            0,
            ID_MESSAGE,
            &Dict::new().with(b"fd", Object::Fd(A)),
        ),
    );
    row(
        "endpoint",
        &msg(
            REPLY,
            MOVE_SEND_ONCE,
            0,
            0,
            ID_ASYNC_REPLY,
            &Dict::new().with(b"ep", Object::Endpoint(B)),
        ),
    );
    let types = Dict::new()
        .with(b"null", Object::Null)
        .with(b"b", Object::Bool(false))
        .with(b"u", Object::Uint64(7))
        .with(b"d", Object::double(-0.5))
        .with(b"date", Object::Date(-1))
        .with(b"uuid", Object::Uuid(*b"0123456789abcdef"))
        .with(
            b"arr",
            Object::Array(vec![
                Object::string(b""),
                Object::Dictionary(Dict::new().with(b"k", Object::Int64(-1))),
            ]),
        );
    row("types", &msg(SVC, COPY_SEND, 0, 0, ID_MESSAGE, &types));
    let json = format!(
        "{{\n  \"v\": 0,\n  \"messages\": [\n{}\n  ]\n}}\n",
        rows.join(",\n")
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json");
    if std::env::var_os("TIROL_WRITE_VECTOR").is_some() {
        std::fs::write(path, &json).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        json,
        "vectors/v0.json is stale"
    );
}
