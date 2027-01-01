//! Ethernet II and unfragmented IPv4. No offload assumptions.
use tirol_network::SockAddr;
pub const SYN: u8 = 2;
pub const ACK: u8 = 16;
pub const FIN: u8 = 1;
pub const RST: u8 = 4;
pub const MSS: usize = 1460;

#[derive(Clone, Copy)]
pub struct Path {
    pub local: SockAddr,
    pub remote: SockAddr,
    pub peer_mac: [u8; 6],
}

#[derive(Default)]
pub(crate) struct Seg<'a> {
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub win: u16,
    pub mss: Option<u16>,
    pub data: &'a [u8],
}

fn sum(b: &[u8]) -> u32 {
    b.chunks(2)
        .map(|w| u16::from_be_bytes([w[0], w.get(1).copied().unwrap_or(0)]) as u32)
        .sum()
}
fn checksum(mut s: u32) -> u16 {
    while s > 65535 {
        s = (s & 65535) + (s >> 16)
    }
    !(s as u16)
}
fn tcp_sum(ip: &[u8], tcp: &[u8]) -> u16 {
    checksum(sum(&ip[12..20]) + 6 + tcp.len() as u32 + sum(tcp))
}
fn word(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([b[i], b[i + 1]])
}
fn put(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_be_bytes())
}
impl Path {
    pub(crate) fn encode(&self, mac: [u8; 6], s: Seg, b: &mut [u8]) -> usize {
        let h = if s.flags & SYN != 0 { 24 } else { 20 };
        let n = 34 + h + s.data.len();
        b[..n].fill(0);
        b[..6].copy_from_slice(&self.peer_mac);
        b[6..12].copy_from_slice(&mac);
        put(b, 12, 0x800);
        let (ip, t) = b[14..n].split_at_mut(20);
        ip[0] = 0x45;
        put(ip, 2, (n - 14) as u16);
        ip[6] = 64;
        ip[8] = 64;
        ip[9] = 6;
        ip[12..16].copy_from_slice(&self.local.ip.0);
        ip[16..20].copy_from_slice(&self.remote.ip.0);
        let c = checksum(sum(ip));
        put(ip, 10, c);
        put(t, 0, self.local.port);
        put(t, 2, self.remote.port);
        t[4..8].copy_from_slice(&s.seq.to_be_bytes());
        t[8..12].copy_from_slice(&s.ack.to_be_bytes());
        t[12] = (h * 4) as u8;
        t[13] = s.flags;
        put(t, 14, s.win);
        if h == 24 {
            t[20..22].copy_from_slice(&[2, 4]);
            put(t, 22, MSS as u16)
        }
        t[h..].copy_from_slice(s.data);
        let c = tcp_sum(ip, t);
        put(t, 16, c);
        n
    }
    pub(crate) fn decode<'a>(&self, mac: [u8; 6], b: &'a [u8]) -> Option<Seg<'a>> {
        if b.len() < 54 || b[..6] != mac || b[6..12] != self.peer_mac || word(b, 12) != 0x800 {
            return None;
        }
        let ip = &b[14..];
        if ip[0] != 0x45
            || ip[9] != 6
            || word(ip, 6) & 0xbfff != 0
            || checksum(sum(&ip[..20])) != 0
            || ip[12..16] != self.remote.ip.0
            || ip[16..20] != self.local.ip.0
        {
            return None;
        }
        let t = ip.get(20..word(ip, 2) as usize)?;
        if t.len() < 20
            || word(t, 0) != self.remote.port
            || word(t, 2) != self.local.port
            || tcp_sum(ip, t) != 0
        {
            return None;
        }
        let h = (t[12] >> 4) as usize * 4;
        let mut opts = t.get(20..h)?;
        let mut mss = None;
        while !opts.is_empty() {
            match opts[0] {
                0 => break,
                1 => opts = &opts[1..],
                kind => {
                    let n = *opts.get(1)? as usize;
                    if n < 2 || n > opts.len() {
                        return None;
                    }
                    if kind == 2 {
                        if n != 4 || word(opts, 2) == 0 {
                            return None;
                        }
                        mss = Some(word(opts, 2));
                    }
                    opts = &opts[n..]
                }
            }
        }
        Some(Seg {
            seq: u32::from_be_bytes(t[4..8].try_into().ok()?),
            ack: u32::from_be_bytes(t[8..12].try_into().ok()?),
            flags: t[13],
            win: word(t, 14),
            mss,
            data: &t[h..],
        })
    }
}

#[test]
fn validate_before_delivery() {
    use tirol_network::Ipv4;
    let a = SockAddr::new(Ipv4([10, 0, 88, 2]), 1234);
    let b = SockAddr::new(Ipv4([10, 0, 88, 3]), 80);
    let tx = Path {
        local: a,
        remote: b,
        peer_mac: [2; 6],
    };
    let rx = Path {
        local: b,
        remote: a,
        peer_mac: [1; 6],
    };
    let mut buf = [0; 64];
    let n = tx.encode(
        [1; 6],
        Seg {
            flags: SYN,
            ..Seg::default()
        },
        &mut buf,
    );
    for len in 0..n {
        assert!(rx.decode([2; 6], &buf[..len]).is_none());
    }
    assert_eq!(rx.decode([2; 6], &buf[..n]).unwrap().mss, Some(1460));
    for i in 0..n {
        buf[i] ^= 1;
        assert!(rx.decode([2; 6], &buf[..n]).is_none());
        buf[i] ^= 1;
    }
    // Malformed option with valid transport checksum.
    buf[55] = 0;
    put(&mut buf, 50, 0);
    let sum = tcp_sum(&buf[14..34], &buf[34..n]);
    put(&mut buf, 50, sum);
    assert!(rx.decode([2; 6], &buf[..n]).is_none());
}
