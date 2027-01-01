//! DNS messages (RFC 1035, A records, class IN) and a resolver that only asks the fixture
//! servers the policy allows. It never forwards and never falls back to another server.
use crate::seg::{Endpoint, Usock};
use crate::{Env, Ipv4, NetError, Nic, SockAddr};

pub const MAX_NAME: usize = 253;
pub const MAX_MSG: usize = 512;
const HDR: usize = 12;
const T_A: u16 = 1;
const C_IN: u16 = 1;
pub const RCODE_OK: u8 = 0;
pub const RCODE_SERVFAIL: u8 = 2;
pub const RCODE_NXDOMAIN: u8 = 3;

/// A lower-cased, validated name.
#[derive(Clone, Copy)]
pub struct Name {
    buf: [u8; MAX_NAME],
    len: usize,
}

impl Name {
    /// Letters, digits and hyphens; labels 1..=63 bytes, not starting or ending with a
    /// hyphen; at most 253 bytes; one optional trailing dot.
    pub fn parse(s: &str) -> Result<Self, NetError> {
        let s = s.strip_suffix('.').unwrap_or(s).as_bytes();
        if s.is_empty() || s.len() > MAX_NAME {
            return Err(NetError::Invalid);
        }
        for label in s.split(|&b| b == b'.') {
            let ok = (1..=63).contains(&label.len())
                && label
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
                && label[0] != b'-'
                && label[label.len() - 1] != b'-';
            if !ok {
                return Err(NetError::Invalid);
            }
        }
        let mut n = Name {
            buf: [0; MAX_NAME],
            len: s.len(),
        };
        for (d, b) in n.buf.iter_mut().zip(s) {
            *d = b.to_ascii_lowercase();
        }
        Ok(n)
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }
    fn is_localhost(&self) -> bool {
        let b = self.as_bytes();
        b == b"localhost" || b.ends_with(b".localhost")
    }
}

fn put(out: &mut [u8], at: &mut usize, b: &[u8]) -> Result<(), NetError> {
    let d = out.get_mut(*at..*at + b.len()).ok_or(NetError::MsgSize)?;
    d.copy_from_slice(b);
    *at += b.len();
    Ok(())
}

fn put_name(out: &mut [u8], at: &mut usize, n: &Name) -> Result<(), NetError> {
    for label in n.as_bytes().split(|&b| b == b'.') {
        put(out, at, &[label.len() as u8])?;
        put(out, at, label)?;
    }
    put(out, at, &[0])
}

fn header(out: &mut [u8], id: u16, flags: u16, an: u16) -> Result<usize, NetError> {
    let mut at = 0;
    put(out, &mut at, &id.to_be_bytes())?;
    put(out, &mut at, &flags.to_be_bytes())?;
    put(out, &mut at, &1u16.to_be_bytes())?;
    put(out, &mut at, &an.to_be_bytes())?;
    put(out, &mut at, &[0, 0, 0, 0])?;
    Ok(at)
}

/// A standard query for the A record of `name` (RD clear: the fixtures are authoritative).
pub fn encode_query(id: u16, name: &Name, out: &mut [u8]) -> Result<usize, NetError> {
    let mut at = header(out, id, 0, 0)?;
    put_name(out, &mut at, name)?;
    put(out, &mut at, &T_A.to_be_bytes())?;
    put(out, &mut at, &C_IN.to_be_bytes())?;
    Ok(at)
}

/// An authoritative response with `rcode` and, if given, one A record.
pub fn encode_response(
    id: u16,
    name: &Name,
    rcode: u8,
    answer: Option<Ipv4>,
    out: &mut [u8],
) -> Result<usize, NetError> {
    let flags = 0x8400 | u16::from(rcode & 0xf); // QR, AA
    let mut at = header(out, id, flags, answer.is_some() as u16)?;
    put_name(out, &mut at, name)?;
    put(out, &mut at, &T_A.to_be_bytes())?;
    put(out, &mut at, &C_IN.to_be_bytes())?;
    if let Some(ip) = answer {
        put(out, &mut at, &[0xc0, HDR as u8])?; // pointer to the question name
        put(out, &mut at, &T_A.to_be_bytes())?;
        put(out, &mut at, &C_IN.to_be_bytes())?;
        put(out, &mut at, &60u32.to_be_bytes())?;
        put(out, &mut at, &4u16.to_be_bytes())?;
        put(out, &mut at, &ip.0)?;
    }
    Ok(at)
}

fn be16(m: &[u8], at: usize) -> Result<u16, NetError> {
    let b = m.get(at..at + 2).ok_or(NetError::BadResponse)?;
    Ok(u16::from_be_bytes([b[0], b[1]]))
}

/// Read a (possibly compressed) name at `at` into `out` (dotted, lower case). Returns the
/// offset after the name in the message and the name's length.
fn read_name(
    m: &[u8],
    mut at: usize,
    out: &mut [u8; MAX_NAME + 1],
) -> Result<(usize, usize), NetError> {
    let mut len = 0;
    let mut end = None;
    for _ in 0..128 {
        let l = *m.get(at).ok_or(NetError::BadResponse)? as usize;
        match l & 0xc0 {
            0x00 if l == 0 => {
                return Ok((end.unwrap_or(at + 1), len));
            }
            0x00 => {
                let label = m.get(at + 1..at + 1 + l).ok_or(NetError::BadResponse)?;
                let need = len + usize::from(len > 0) + l;
                if need > MAX_NAME {
                    return Err(NetError::BadResponse);
                }
                if len > 0 {
                    out[len] = b'.';
                    len += 1;
                }
                for &b in label {
                    out[len] = b.to_ascii_lowercase();
                    len += 1;
                }
                at += 1 + l;
            }
            0xc0 => {
                let p = (usize::from(be16(m, at)?) & 0x3fff) as usize;
                end.get_or_insert(at + 2);
                if p >= at {
                    return Err(NetError::BadResponse); // only backward pointers
                }
                at = p;
            }
            _ => return Err(NetError::BadResponse),
        }
    }
    Err(NetError::BadResponse)
}

/// Server side: the id and name of a standard A/IN query.
pub fn parse_query(m: &[u8]) -> Result<(u16, Name), NetError> {
    let id = be16(m, 0).map_err(|_| NetError::Invalid)?;
    let flags = be16(m, 2).map_err(|_| NetError::Invalid)?;
    if flags & 0xf800 != 0 || be16(m, 4)? != 1 {
        return Err(NetError::Invalid);
    }
    let mut raw = [0u8; MAX_NAME + 1];
    let (at, len) = read_name(m, HDR, &mut raw).map_err(|_| NetError::Invalid)?;
    if be16(m, at)? != T_A || be16(m, at + 2)? != C_IN {
        return Err(NetError::Unsupported);
    }
    let s = core::str::from_utf8(&raw[..len]).map_err(|_| NetError::Invalid)?;
    Ok((id, Name::parse(s)?))
}

/// Client side: check that `m` answers query `id` for `name`, then return the first A record.
pub fn parse_response(m: &[u8], id: u16, name: &Name) -> Result<Ipv4, NetError> {
    if m.len() < HDR || be16(m, 0)? != id {
        return Err(NetError::BadResponse);
    }
    let flags = be16(m, 2)?;
    if flags & 0x8000 == 0 || flags & 0x7800 != 0 || flags & 0x0200 != 0 {
        return Err(NetError::BadResponse); // not a response, not a query opcode, or truncated
    }
    match (flags & 0xf) as u8 {
        RCODE_OK => {}
        RCODE_NXDOMAIN => return Err(NetError::NameNotFound),
        _ => return Err(NetError::ServerFailure),
    }
    if be16(m, 4)? != 1 {
        return Err(NetError::BadResponse);
    }
    let ancount = be16(m, 6)?;
    let mut raw = [0u8; MAX_NAME + 1];
    let (mut at, len) = read_name(m, HDR, &mut raw)?;
    if &raw[..len] != name.as_bytes() || be16(m, at)? != T_A || be16(m, at + 2)? != C_IN {
        return Err(NetError::BadResponse);
    }
    at += 4;
    for _ in 0..ancount {
        let (next, len) = read_name(m, at, &mut raw)?;
        let ty = be16(m, next)?;
        let class = be16(m, next + 2)?;
        let rdlen = usize::from(be16(m, next + 8)?);
        let rdata = m
            .get(next + 10..next + 10 + rdlen)
            .ok_or(NetError::BadResponse)?;
        if ty == T_A && class == C_IN && &raw[..len] == name.as_bytes() {
            if rdlen != 4 {
                return Err(NetError::BadResponse);
            }
            return Ok(Ipv4([rdata[0], rdata[1], rdata[2], rdata[3]]));
        }
        at = next + 10 + rdlen;
    }
    Err(NetError::NameNotFound) // NODATA: the name exists without an A record
}

/// Resolve `name` by asking `server` (which the endpoint's policy must allow).
/// `localhost` and `*.localhost` answer 127.0.0.1 without a query (RFC 6761).
/// Answers with the wrong id or from another address are ignored, not trusted.
pub fn resolve<N: Nic>(
    ep: &mut Endpoint<N>,
    sock: Usock,
    server: SockAddr,
    name: &str,
    id: u16,
    env: &mut dyn Env,
    timeout: u64,
) -> Result<Ipv4, NetError> {
    let name = Name::parse(name)?;
    if name.is_localhost() {
        return Ok(Ipv4::LOOPBACK);
    }
    let mut q = [0u8; MAX_MSG];
    let n = encode_query(id, &name, &mut q)?;
    let start = env.now();
    ep.send_to(sock, server, &q[..n], env, timeout)?;
    let mut r = [0u8; MAX_MSG];
    loop {
        let left = timeout.saturating_sub(env.now().saturating_sub(start));
        if left == 0 {
            return Err(NetError::TimedOut);
        }
        let (k, from) = ep.recv_from(sock, &mut r, env, left)?;
        if from != server || k < 2 || r[..2] != id.to_be_bytes() {
            continue;
        }
        return parse_response(&r[..k], id, &name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nm(s: &str) -> Name {
        Name::parse(s).unwrap()
    }

    #[test]
    fn names() {
        assert_eq!(nm("Fixture.Tirol.TEST.").as_str(), "fixture.tirol.test");
        for bad in [
            "",
            ".",
            "a..b",
            "-a.b",
            "a-.b",
            "a_b.c",
            "a b",
            &"x".repeat(64),
            &["abc"; 64].join("."),
        ] {
            assert!(Name::parse(bad).is_err(), "{bad:?}");
        }
        assert!(nm("localhost").is_localhost());
        assert!(nm("a.localhost").is_localhost());
        assert!(!nm("localhost.example").is_localhost());
    }

    /// Known answer: the exact bytes of a query, written out by hand from RFC 1035 4.1.
    #[test]
    fn query_known_answer() {
        let mut out = [0u8; 64];
        let n = encode_query(0x1234, &nm("a.bc"), &mut out).unwrap();
        assert_eq!(
            &out[..n],
            &[0x12, 0x34, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, b'a', 2, b'b', b'c', 0, 0, 1, 0, 1]
        );
        assert_eq!(parse_query(&out[..n]).unwrap().1.as_str(), "a.bc");
    }

    #[test]
    fn response_round_trip_and_codes() {
        let name = nm("fixture.tirol.test");
        let mut out = [0u8; MAX_MSG];
        let ip = Ipv4::new(10, 0, 88, 1);
        let n = encode_response(7, &name, RCODE_OK, Some(ip), &mut out).unwrap();
        assert_eq!(parse_response(&out[..n], 7, &name), Ok(ip));
        assert_eq!(
            parse_response(&out[..n], 8, &name),
            Err(NetError::BadResponse),
            "id"
        );
        assert_eq!(
            parse_response(&out[..n], 7, &nm("other.tirol.test")),
            Err(NetError::BadResponse),
            "question mismatch"
        );
        let n = encode_response(7, &name, RCODE_NXDOMAIN, None, &mut out).unwrap();
        assert_eq!(
            parse_response(&out[..n], 7, &name),
            Err(NetError::NameNotFound)
        );
        let n = encode_response(7, &name, RCODE_SERVFAIL, None, &mut out).unwrap();
        assert_eq!(
            parse_response(&out[..n], 7, &name),
            Err(NetError::ServerFailure)
        );
        let n = encode_response(7, &name, RCODE_OK, None, &mut out).unwrap();
        assert_eq!(
            parse_response(&out[..n], 7, &name),
            Err(NetError::NameNotFound),
            "NODATA"
        );
    }

    #[test]
    fn response_rejects_malformed() {
        let name = nm("fixture.tirol.test");
        let mut out = [0u8; MAX_MSG];
        let n =
            encode_response(7, &name, RCODE_OK, Some(Ipv4::new(10, 0, 88, 1)), &mut out).unwrap();
        for cut in 0..n {
            assert!(
                parse_response(&out[..cut], 7, &name).is_err(),
                "truncated at {cut}"
            );
        }
        let mut m = out;
        m[2] &= 0x7f; // QR clear: a query, not a response
        assert_eq!(
            parse_response(&m[..n], 7, &name),
            Err(NetError::BadResponse)
        );
        let mut m = out;
        m[2] |= 0x02; // TC
        assert_eq!(
            parse_response(&m[..n], 7, &name),
            Err(NetError::BadResponse)
        );
        let mut m = out;
        let p = n - 16; // answer's name pointer
        assert_eq!(m[p], 0xc0);
        m[p + 1] = (p + 1) as u8; // forward pointer / loop
        assert_eq!(
            parse_response(&m[..n], 7, &name),
            Err(NetError::BadResponse)
        );
        let mut m = out;
        m[n - 5] = 5; // rdlength 5 past the end
        assert_eq!(
            parse_response(&m[..n], 7, &name),
            Err(NetError::BadResponse)
        );
    }
}
