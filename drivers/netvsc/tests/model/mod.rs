//! Host model for AZ07: the Hyper-V netvsp host side of one network channel, plus a minimal
//! Azure-like fabric behind it (DHCP server, default gateway answering ARP, one TCP endpoint).
//!
//! Written separately from `src/`: it does not call the driver's parsers or encoders. It
//! builds host messages from the same public layouts (NetVSP, RNDIS, RFC 768/791/793/826/
//! 2131) and checks every guest message strictly; anything wrong goes into `errors`, which
//! each test asserts is empty. Fault hooks inject the malformed input the negative tests use.

#![allow(dead_code, clippy::too_many_arguments)]

use std::collections::{HashMap, VecDeque};
use tirol_netvsc::{Error, Received, Region, Transport};

pub const PAGE: usize = 4096;
pub const MODEL_MAC: [u8; 6] = [0x00, 0x15, 0x5d, 0x07, 0x00, 0x01];
pub const GW_MAC: [u8; 6] = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc];
pub const GW_IP: [u8; 4] = [10, 0, 0, 1];
pub const LEASE_IP: [u8; 4] = [10, 0, 0, 4];
pub const DHCP_SERVER: [u8; 4] = [168, 63, 129, 16];
pub const ENDPOINT: [u8; 4] = [203, 0, 113, 10];
pub const ENDPOINT_PORT: u16 = 80;
pub const ENDPOINT_ISS: u32 = 0x1000_0000;
pub const SUB_ALLOC: usize = 1728;
pub const SEND_SECTION: usize = 6144;

#[repr(C, align(4096))]
#[derive(Clone)]
struct Page([u8; PAGE]);

fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn w32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn nb16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}
fn nb32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes(b[o..o + 4].try_into().unwrap())
}

#[derive(Clone, Debug)]
pub struct Pkt {
    pub kind: u16,
    pub tid: u64,
    pub head: Vec<u8>,
    pub payload: Vec<u8>,
}

#[derive(Default, Clone)]
pub struct Faults {
    /// RNDIS INITIALIZE_CMPLT status (0 = success).
    pub rndis_init_status: u32,
    /// Drop the first DHCPDISCOVER.
    pub drop_first_discover: bool,
    /// Answer the first DISCOVER with an OFFER for another transaction first (different xid
    /// and client address, different address offered).
    pub foreign_offer_first: bool,
    /// First OFFER carries a corrupted IPv4 header checksum.
    pub bad_ip_checksum_first_offer: bool,
    /// Answer every SYN with a SYN-ACK that acknowledges the wrong number.
    pub wrong_ack_only: bool,
    /// Send one wrong-ack SYN-ACK before the right one.
    pub wrong_ack_first: bool,
    /// Answer SYN with RST.
    pub refuse: bool,
    /// Send this many extra (stray) RNDIS_PKT completions with unknown ids after the first
    /// data send.
    pub stray_completions: u32,
}

pub struct Model {
    mem: Vec<Box<[Page]>>,
    next_gpa: u64,
    gpadls: Vec<(u32, Region)>,
    /// NetVSP versions the host accepts.
    pub versions: Vec<u32>,
    pub nvsp_version: Option<u32>,
    pub inits_seen: Vec<u32>,
    pub ndis_config: Option<(u32, u64)>,
    pub ndis_version: Option<(u32, u32)>,
    recv: Option<Region>,
    recv_end: usize,
    send: Option<Region>,
    slots: Vec<bool>,
    inflight: HashMap<u64, Vec<usize>>,
    next_tid: u64,
    pub to_guest: VecDeque<Pkt>,
    pub mac: [u8; 6],
    pub filter: Option<u32>,
    pub rndis_initialized: bool,
    pub guest_frames: Vec<Vec<u8>>,
    pub guest_completions: u32,
    pub keepalive_cmplts: u32,
    pub errors: Vec<String>,
    pub faults: Faults,
    pub fabric: Fabric,
    pub data_sends: u32,
    /// Largest number of receive slots in use at once.
    pub peak_slots: usize,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub fn new() -> Model {
        Model {
            mem: Vec::new(),
            next_gpa: 0x1_0000_0000,
            gpadls: Vec::new(),
            versions: vec![
                0x0006_0001,
                0x0006_0000,
                0x0005_0000,
                0x0004_0000,
                0x0003_0002,
                2,
            ],
            nvsp_version: None,
            inits_seen: Vec::new(),
            ndis_config: None,
            ndis_version: None,
            recv: None,
            recv_end: 0,
            send: None,
            slots: Vec::new(),
            inflight: HashMap::new(),
            next_tid: 0x7000,
            to_guest: VecDeque::new(),
            mac: MODEL_MAC,
            filter: None,
            rndis_initialized: false,
            guest_frames: Vec::new(),
            guest_completions: 0,
            keepalive_cmplts: 0,
            errors: Vec::new(),
            faults: Faults::default(),
            fabric: Fabric::default(),
            data_sends: 0,
            peak_slots: 0,
        }
    }

    fn err(&mut self, s: impl Into<String>) {
        self.errors.push(s.into());
    }

    fn region_of(&self, gpadl: u32) -> Option<Region> {
        self.gpadls.iter().find(|g| g.0 == gpadl).map(|g| g.1)
    }

    fn complete(&mut self, tid: u64, words: &[u32]) {
        let mut p = Vec::new();
        for w in words {
            w32(&mut p, *w);
        }
        p.resize(40, 0);
        self.to_guest.push_back(Pkt {
            kind: 11,
            tid,
            head: Vec::new(),
            payload: p,
        });
    }

    pub fn slots_in_use(&self) -> usize {
        self.slots.iter().filter(|s| **s).count()
    }
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }
    pub fn recv_len(&self) -> usize {
        self.recv.map(|r| r.len()).unwrap_or(0)
    }

    // ---- host to guest ----------------------------------------------------------------

    /// Place each message in its own receive slot and send one transfer-page packet naming
    /// them, in order. Returns false (and records an error) if the buffer is exhausted.
    pub fn deliver_rndis(&mut self, msgs: &[Vec<u8>]) -> bool {
        let Some(recv) = self.recv else {
            self.err("deliver before receive buffer");
            return false;
        };
        let mut used = Vec::new();
        let mut ranges = Vec::new();
        for m in msgs {
            assert!(m.len() <= SUB_ALLOC, "model message larger than a slot");
            let Some(i) = self.slots.iter().position(|s| !s) else {
                self.err("receive buffer exhausted (guest not completing)");
                for &i in &used {
                    self.slots[i] = false;
                }
                return false;
            };
            self.slots[i] = true;
            used.push(i);
            recv.write_bytes(i * SUB_ALLOC, m);
            ranges.push(((i * SUB_ALLOC) as u32, m.len() as u32));
        }
        self.peak_slots = self.peak_slots.max(self.slots_in_use());
        let mut head = Vec::new();
        head.extend_from_slice(&0xcafeu16.to_le_bytes());
        head.push(0);
        head.push(0);
        w32(&mut head, ranges.len() as u32);
        for (off, n) in ranges {
            w32(&mut head, n);
            w32(&mut head, off);
        }
        self.push_xfer(head, used);
        true
    }

    fn push_xfer(&mut self, head: Vec<u8>, used: Vec<usize>) {
        let tid = self.next_tid;
        self.next_tid += 1;
        let mut p = Vec::new();
        w32(&mut p, 107);
        w32(&mut p, 0);
        w32(&mut p, 0xffff_ffff);
        p.resize(40, 0);
        self.inflight.insert(tid, used);
        self.to_guest.push_back(Pkt {
            kind: 7,
            tid,
            head,
            payload: p,
        });
    }

    /// A transfer-page packet with a caller-built header (for malformed-range tests).
    pub fn deliver_raw_xfer(&mut self, head: Vec<u8>, payload_type: u32) {
        let tid = self.next_tid;
        self.next_tid += 1;
        let mut p = Vec::new();
        w32(&mut p, payload_type);
        p.resize(40, 0);
        self.inflight.insert(tid, Vec::new());
        self.to_guest.push_back(Pkt {
            kind: 7,
            tid,
            head,
            payload: p,
        });
    }

    pub fn packet_msg(frame: &[u8]) -> Vec<u8> {
        let mut m = Vec::new();
        w32(&mut m, 1);
        w32(&mut m, (44 + frame.len()) as u32);
        w32(&mut m, 36);
        w32(&mut m, frame.len() as u32);
        m.resize(44, 0);
        m.extend_from_slice(frame);
        m
    }

    pub fn deliver_frames(&mut self, frames: &[Vec<u8>]) -> bool {
        let msgs: Vec<Vec<u8>> = frames.iter().map(|f| Self::packet_msg(f)).collect();
        self.deliver_rndis(&msgs)
    }

    pub fn indicate_status(&mut self, status: u32) {
        let mut m = Vec::new();
        w32(&mut m, 7);
        w32(&mut m, 20);
        w32(&mut m, status);
        w32(&mut m, 0);
        w32(&mut m, 0);
        self.deliver_rndis(&[m]);
    }

    pub fn keepalive(&mut self, req: u32) {
        let mut m = Vec::new();
        w32(&mut m, 8);
        w32(&mut m, 12);
        w32(&mut m, req);
        self.deliver_rndis(&[m]);
    }

    // ---- guest to host: NetVSP --------------------------------------------------------

    fn nvsp(&mut self, tid: u64, p: &[u8], want: bool) {
        if p.len() < 32 {
            self.err(format!("nvsp message {} bytes, below 32", p.len()));
            return;
        }
        let t = le32(p, 0);
        match t {
            1 => {
                let (min, max) = (le32(p, 4), le32(p, 8));
                self.inits_seen.push(max);
                if !want {
                    self.err("INIT without completion requested");
                }
                let ok = min <= max && self.versions.contains(&max);
                if ok {
                    self.nvsp_version = Some(max);
                }
                self.complete(tid, &[2, max, 0, if ok { 1 } else { 2 }]);
            }
            125 => {
                if self.nvsp_version == Some(2) {
                    self.err("NDIS config sent on NetVSP 1");
                }
                self.ndis_config = Some((
                    le32(p, 4),
                    u64::from_le_bytes(p[12..20].try_into().unwrap()),
                ));
            }
            100 => {
                if self.nvsp_version.is_none() {
                    self.err("NDIS version before INIT");
                }
                self.ndis_version = Some((le32(p, 4), le32(p, 8)));
            }
            101 => {
                let (g, id) = (le32(p, 4), le16(p, 8));
                if id != 0xcafe {
                    self.err(format!("receive buffer id {id:#x}"));
                }
                if self.ndis_version.is_none() {
                    self.err("receive buffer before NDIS version");
                }
                let Some(r) = self.region_of(g) else {
                    self.err("receive buffer: unknown gpadl");
                    self.complete(tid, &[102, 2, 0]);
                    return;
                };
                let n = r.len() / SUB_ALLOC;
                self.recv = Some(r);
                self.recv_end = n * SUB_ALLOC;
                self.slots = vec![false; n];
                self.complete(
                    tid,
                    &[
                        102,
                        1,
                        1,
                        0,
                        SUB_ALLOC as u32,
                        n as u32,
                        self.recv_end as u32,
                    ],
                );
            }
            104 => {
                let g = le32(p, 4);
                let Some(r) = self.region_of(g) else {
                    self.err("send buffer: unknown gpadl");
                    self.complete(tid, &[105, 2, 0]);
                    return;
                };
                self.send = Some(r);
                self.complete(tid, &[105, 1, SEND_SECTION as u32]);
            }
            107 => {
                let (chan, sec, size) = (le32(p, 4), le32(p, 8), le32(p, 12) as usize);
                let Some(s) = self.send else {
                    self.err("RNDIS before send buffer");
                    return;
                };
                if sec == 0xffff_ffff
                    || (sec as usize + 1) * SEND_SECTION > s.len()
                    || size > SEND_SECTION
                {
                    self.err(format!("bad send section {sec} size {size}"));
                    return;
                }
                let mut m = vec![0u8; size];
                s.read_bytes(sec as usize * SEND_SECTION, &mut m);
                if !want {
                    self.err("RNDIS_PKT without completion requested");
                }
                self.complete(tid, &[108, 1]);
                self.rndis(chan, &m);
            }
            _ => self.err(format!("unexpected nvsp type {t}")),
        }
    }

    // ---- guest to host: RNDIS ---------------------------------------------------------

    fn rndis(&mut self, chan: u32, m: &[u8]) {
        if m.len() < 8 || le32(m, 4) as usize != m.len() {
            self.err(format!("rndis length field vs size {}", m.len()));
            return;
        }
        let t = le32(m, 0);
        if (t == 1) != (chan == 0) {
            self.err(format!("rndis type {t:#x} on channel {chan}"));
        }
        match t {
            2 => {
                if m.len() != 24 || le32(m, 12) != 1 || le32(m, 16) != 0 {
                    self.err("rndis INITIALIZE shape");
                }
                let req = le32(m, 8);
                let st = self.faults.rndis_init_status;
                self.rndis_initialized = st == 0;
                let mut c = Vec::new();
                for w in [0x8000_0002, 52, req, st, 1, 0, 0, 0, 1, 0x4000, 3, 0, 0] {
                    w32(&mut c, w);
                }
                self.deliver_rndis(&[c]);
            }
            4 => {
                let (req, oid) = (le32(m, 8), le32(m, 12));
                if !self.rndis_initialized {
                    self.err("rndis QUERY before INITIALIZE");
                }
                let mut c = Vec::new();
                if oid == 0x0101_0101 {
                    for w in [0x8000_0004, 30, req, 0, 6, 16] {
                        w32(&mut c, w);
                    }
                    c.extend_from_slice(&self.mac);
                } else {
                    for w in [0x8000_0004, 24, req, 0xc000_00bb, 0, 0] {
                        w32(&mut c, w);
                    }
                }
                self.deliver_rndis(&[c]);
            }
            5 => {
                let (req, oid, len, off) = (le32(m, 8), le32(m, 12), le32(m, 16), le32(m, 20));
                let at = 8 + off as usize;
                if len != 4 || at + 4 > m.len() {
                    self.err("rndis SET buffer");
                    return;
                }
                if oid == 0x0001_010e {
                    self.filter = Some(le32(m, at));
                } else {
                    self.err(format!("rndis SET oid {oid:#x}"));
                }
                let mut c = Vec::new();
                for w in [0x8000_0005, 16, req, 0] {
                    w32(&mut c, w);
                }
                self.deliver_rndis(&[c]);
            }
            0x8000_0008 => {
                self.keepalive_cmplts += 1;
            }
            1 => {
                let (doff, dlen) = (le32(m, 8) as usize, le32(m, 12) as usize);
                if doff != 36 || 8 + doff + dlen != m.len() {
                    self.err(format!("rndis PACKET offsets {doff} {dlen} in {}", m.len()));
                    return;
                }
                if le32(m, 16) != 0 || le32(m, 20) != 0 || le32(m, 28) != 0 || le32(m, 32) != 0 {
                    self.err("rndis PACKET with OOB or per-packet info");
                }
                let frame = m[44..].to_vec();
                self.data_sends += 1;
                if self.data_sends == 1 {
                    for k in 0..self.faults.stray_completions {
                        self.complete(0x5345_4e44_0000_0000 | (200 + u64::from(k)), &[108, 1]);
                    }
                }
                self.guest_frames.push(frame.clone());
                let (out, errs) = self.fabric.handle(&frame, &self.faults.clone(), self.mac);
                self.errors.extend(errs);
                if !out.is_empty() {
                    self.deliver_frames(&out);
                }
            }
            _ => self.err(format!("unexpected rndis type {t:#x}")),
        }
    }
}

impl Transport for Model {
    fn alloc(&mut self, pages: usize) -> Option<Region> {
        let mut b: Box<[Page]> = vec![Page([0; PAGE]); pages].into_boxed_slice();
        let ptr = b.as_mut_ptr() as *mut u8;
        let gpa = self.next_gpa;
        self.next_gpa += (pages * PAGE) as u64;
        self.mem.push(b);
        // SAFETY: the pages live in `self.mem` for the model's lifetime, are 4 KiB aligned
        // and are only accessed through `Region`s.
        Some(unsafe { Region::new(gpa, ptr, pages * PAGE) })
    }

    fn create_gpadl(&mut self, region: &Region) -> Result<u32, Error> {
        let h = 0xe1e1_0000 + self.gpadls.len() as u32;
        self.gpadls.push((h, *region));
        Ok(h)
    }

    fn send_inband(&mut self, tid: u64, payload: &[u8], want: bool) -> Result<(), Error> {
        self.nvsp(tid, payload, want);
        Ok(())
    }

    fn send_completion(&mut self, tid: u64, payload: &[u8]) -> Result<(), Error> {
        let Some(used) = self.inflight.remove(&tid) else {
            self.err(format!("completion for unknown packet {tid:#x}"));
            return Ok(());
        };
        if payload.len() < 8 || le32(payload, 0) != 108 || le32(payload, 4) != 1 {
            self.err("receive completion is not RNDIS_PKT_COMPLETE success");
        }
        for i in used {
            self.slots[i] = false;
        }
        self.guest_completions += 1;
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8]) -> Result<Option<Received>, Error> {
        let Some(p) = self.to_guest.front() else {
            return Ok(None);
        };
        let n = p.head.len() + p.payload.len();
        if n > buf.len() {
            return Err(Error::Transport("model packet too large"));
        }
        let p = self.to_guest.pop_front().unwrap();
        buf[..p.head.len()].copy_from_slice(&p.head);
        buf[p.head.len()..n].copy_from_slice(&p.payload);
        Ok(Some(Received {
            kind: p.kind,
            trans_id: p.tid,
            head_len: p.head.len(),
            len: p.payload.len(),
        }))
    }
}

// ---- fabric ---------------------------------------------------------------------------

#[derive(Default)]
pub struct Fabric {
    pub discovers: u32,
    pub requests: u32,
    pub offers_sent: u32,
    pub acks_sent: u32,
    pub arp_requests: u32,
    pub arp_replies: u32,
    pub syns: u32,
    pub handshake_acked: bool,
    pub rst_after_ack: bool,
    pub client_xid: Option<u32>,
    pub log: Vec<String>,
    pub wrong_acks_sent: u32,
}

fn csum(data: &[u8], init: u32) -> u16 {
    let mut s = init;
    let mut i = 0;
    while i + 1 < data.len() {
        s += u32::from(nb16(data, i));
        i += 2;
    }
    if i < data.len() {
        s += u32::from(data[i]) << 8;
    }
    while s > 0xffff {
        s = (s >> 16) + (s & 0xffff);
    }
    !(s as u16)
}

fn pseudo_sum(src: &[u8], dst: &[u8], proto: u8, len: usize) -> u32 {
    nb16(src, 0) as u32
        + nb16(src, 2) as u32
        + nb16(dst, 0) as u32
        + nb16(dst, 2) as u32
        + proto as u32
        + len as u32
}

fn ip_frame(
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    src: [u8; 4],
    dst: [u8; 4],
    proto: u8,
    l4: &[u8],
) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&dst_mac);
    f.extend_from_slice(&src_mac);
    f.extend_from_slice(&[0x08, 0x00]);
    let total = 20 + l4.len();
    let mut h = vec![
        0x45,
        0,
        (total >> 8) as u8,
        total as u8,
        0,
        1,
        0,
        0,
        128,
        proto,
        0,
        0,
    ];
    h.extend_from_slice(&src);
    h.extend_from_slice(&dst);
    let c = csum(&h, 0);
    h[10] = (c >> 8) as u8;
    h[11] = c as u8;
    f.extend_from_slice(&h);
    f.extend_from_slice(l4);
    f
}

fn udp_frame(
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    src: [u8; 4],
    dst: [u8; 4],
    sp: u16,
    dp: u16,
    data: &[u8],
) -> Vec<u8> {
    let len = 8 + data.len();
    let mut u = Vec::new();
    u.extend_from_slice(&sp.to_be_bytes());
    u.extend_from_slice(&dp.to_be_bytes());
    u.extend_from_slice(&(len as u16).to_be_bytes());
    u.extend_from_slice(&[0, 0]);
    u.extend_from_slice(data);
    let c = csum(&u, pseudo_sum(&src, &dst, 17, len));
    u[6..8].copy_from_slice(&c.to_be_bytes());
    ip_frame(dst_mac, src_mac, src, dst, 17, &u)
}

fn tcp_frame(
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    src: [u8; 4],
    dst: [u8; 4],
    sp: u16,
    dp: u16,
    seq: u32,
    ack: u32,
    flags: u8,
) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend_from_slice(&sp.to_be_bytes());
    t.extend_from_slice(&dp.to_be_bytes());
    t.extend_from_slice(&seq.to_be_bytes());
    t.extend_from_slice(&ack.to_be_bytes());
    t.push(5 << 4);
    t.push(flags);
    t.extend_from_slice(&29200u16.to_be_bytes());
    t.extend_from_slice(&[0, 0, 0, 0]);
    let c = csum(&t, pseudo_sum(&src, &dst, 6, t.len()));
    t[16..18].copy_from_slice(&c.to_be_bytes());
    ip_frame(dst_mac, src_mac, src, dst, 6, &t)
}

pub fn dhcp_reply(msg: u8, xid: u32, chaddr: [u8; 6], yiaddr: [u8; 4]) -> Vec<u8> {
    let mut d = vec![0u8; 236];
    d[0] = 2;
    d[1] = 1;
    d[2] = 6;
    d[4..8].copy_from_slice(&xid.to_be_bytes());
    d[10] = 0x80;
    d[16..20].copy_from_slice(&yiaddr);
    d[20..24].copy_from_slice(&DHCP_SERVER);
    d[28..34].copy_from_slice(&chaddr);
    d.extend_from_slice(&[99, 130, 83, 99]);
    d.extend_from_slice(&[53, 1, msg]);
    d.extend_from_slice(&[54, 4]);
    d.extend_from_slice(&DHCP_SERVER);
    d.extend_from_slice(&[1, 4, 255, 255, 255, 0]);
    d.extend_from_slice(&[3, 4]);
    d.extend_from_slice(&GW_IP);
    d.extend_from_slice(&[6, 4]);
    d.extend_from_slice(&DHCP_SERVER);
    d.extend_from_slice(&[51, 4, 0, 0, 0x0e, 0x10]);
    d.push(0); // a pad option before end
    d.push(255);
    udp_frame([0xff; 6], GW_MAC, DHCP_SERVER, [255; 4], 67, 68, &d)
}

impl Fabric {
    /// Check one guest frame strictly and return the fabric's answers.
    fn handle(
        &mut self,
        f: &[u8],
        faults: &Faults,
        guest_mac: [u8; 6],
    ) -> (Vec<Vec<u8>>, Vec<String>) {
        let mut errs = Vec::new();
        let mut out = Vec::new();
        if f.len() < 14 || f[6..12] != guest_mac {
            errs.push("guest frame with wrong source MAC".into());
            return (out, errs);
        }
        let et = nb16(f, 12);
        if et == 0x0806 {
            if f.len() >= 42 && nb16(f, 20) == 2 {
                // The guest answering our request for its leased address.
                if f[0..6] != GW_MAC
                    || f[32..38] != GW_MAC
                    || f[38..42] != GW_IP
                    || f[22..28] != guest_mac
                {
                    errs.push("bad ARP reply".into());
                } else {
                    self.arp_replies += 1;
                }
                return (out, errs);
            }
            if f.len() < 42 || nb16(f, 20) != 1 || f[0..6] != [0xff; 6] {
                errs.push("bad ARP request".into());
                return (out, errs);
            }
            self.arp_requests += 1;
            let spa: [u8; 4] = f[28..32].try_into().unwrap();
            let tpa: [u8; 4] = f[38..42].try_into().unwrap();
            if tpa == GW_IP {
                let mut r = Vec::new();
                r.extend_from_slice(&guest_mac);
                r.extend_from_slice(&GW_MAC);
                r.extend_from_slice(&[0x08, 0x06, 0, 1, 0x08, 0, 6, 4, 0, 2]);
                r.extend_from_slice(&GW_MAC);
                r.extend_from_slice(&GW_IP);
                r.extend_from_slice(&guest_mac);
                r.extend_from_slice(&spa);
                out.push(r);
                self.log.push(format!("arp who-has {tpa:?}"));
            }
            return (out, errs);
        }
        if et != 0x0800 || f.len() < 34 {
            errs.push(format!("unexpected ethertype {et:#x}"));
            return (out, errs);
        }
        let ip = &f[14..];
        let ihl = usize::from(ip[0] & 15) * 4;
        let total = usize::from(nb16(ip, 2));
        if ip[0] >> 4 != 4 || ihl != 20 || total != ip.len() || csum(&ip[..20], 0) != 0 {
            errs.push("guest IPv4 header invalid (version, length or checksum)".into());
            return (out, errs);
        }
        let (src, dst, proto) = (&ip[12..16], &ip[16..20], ip[9]);
        let l4 = &ip[20..total];
        if csum(l4, pseudo_sum(src, dst, proto, l4.len())) != 0 {
            errs.push(format!("guest L4 checksum wrong (proto {proto})"));
            return (out, errs);
        }
        match proto {
            17 => {
                let (sp, dp) = (nb16(l4, 0), nb16(l4, 2));
                if sp != 68 || dp != 67 || f[0..6] != [0xff; 6] {
                    errs.push("unexpected UDP".into());
                    return (out, errs);
                }
                let d = &l4[8..];
                if d.len() < 240
                    || d[0] != 1
                    || nb32(d, 236) != 0x6382_5363
                    || d[28..34] != guest_mac
                {
                    errs.push("bad DHCP client message".into());
                    return (out, errs);
                }
                let xid = nb32(d, 4);
                let mut o = 240;
                let (mut mt, mut req_ip, mut sid) = (0, None, None);
                while o < d.len() && d[o] != 255 {
                    if d[o] == 0 {
                        o += 1;
                        continue;
                    }
                    let l = usize::from(d[o + 1]);
                    let v = &d[o + 2..o + 2 + l];
                    match d[o] {
                        53 => mt = v[0],
                        50 => req_ip = Some(v.to_vec()),
                        54 => sid = Some(v.to_vec()),
                        _ => {}
                    }
                    o += 2 + l;
                }
                self.client_xid = Some(xid);
                match mt {
                    1 => {
                        self.discovers += 1;
                        if faults.drop_first_discover && self.discovers == 1 {
                            self.log.push("dropped DISCOVER".into());
                            return (out, errs);
                        }
                        if faults.foreign_offer_first && self.discovers == 1 {
                            out.push(dhcp_reply(
                                2,
                                xid ^ 0x5a5a_5a5a,
                                [2, 0, 0, 0, 0, 9],
                                [10, 0, 0, 99],
                            ));
                        }
                        let mut offer = dhcp_reply(2, xid, guest_mac, LEASE_IP);
                        if faults.bad_ip_checksum_first_offer && self.offers_sent == 0 {
                            offer[24] ^= 0x55;
                            self.offers_sent += 1;
                            out.push(offer);
                            out.push(dhcp_reply(2, xid, guest_mac, LEASE_IP));
                        } else {
                            out.push(offer);
                        }
                        self.offers_sent += 1;
                    }
                    3 => {
                        self.requests += 1;
                        if req_ip.as_deref() != Some(&LEASE_IP[..])
                            || sid.as_deref() != Some(&DHCP_SERVER[..])
                        {
                            errs.push("DHCPREQUEST without requested address or server id".into());
                            return (out, errs);
                        }
                        out.push(dhcp_reply(5, xid, guest_mac, LEASE_IP));
                        self.acks_sent += 1;
                    }
                    m => errs.push(format!("DHCP message type {m}")),
                }
            }
            6 => {
                if f[0..6] != GW_MAC || src != LEASE_IP || dst != ENDPOINT {
                    errs.push("TCP not routed via gateway from the leased address".into());
                    return (out, errs);
                }
                let (sp, dp, seq, ack, fl) =
                    (nb16(l4, 0), nb16(l4, 2), nb32(l4, 4), nb32(l4, 8), l4[13]);
                if dp != ENDPOINT_PORT {
                    errs.push("TCP to wrong port".into());
                    return (out, errs);
                }
                match fl {
                    0x02 => {
                        self.syns += 1;
                        let reply = |a: u32, flags: u8| {
                            tcp_frame(
                                guest_mac,
                                GW_MAC,
                                ENDPOINT,
                                LEASE_IP,
                                dp,
                                sp,
                                ENDPOINT_ISS,
                                a,
                                flags,
                            )
                        };
                        if faults.refuse {
                            out.push(reply(seq.wrapping_add(1), 0x14));
                        } else if faults.wrong_ack_only {
                            out.push(reply(seq.wrapping_add(7), 0x12));
                            self.wrong_acks_sent += 1;
                        } else {
                            if faults.wrong_ack_first && self.syns == 1 {
                                out.push(reply(seq.wrapping_add(7), 0x12));
                                self.wrong_acks_sent += 1;
                            }
                            out.push(reply(seq.wrapping_add(1), 0x12));
                        }
                        self.log.push(format!("syn seq={seq:#x}"));
                    }
                    0x10 => {
                        if ack == ENDPOINT_ISS.wrapping_add(1) {
                            self.handshake_acked = true;
                            self.log.push("handshake acked".into());
                        } else {
                            errs.push(format!("final ACK acknowledges {ack:#x}"));
                        }
                    }
                    0x14 | 0x04 => {
                        if self.handshake_acked {
                            self.rst_after_ack = true;
                        }
                    }
                    x => errs.push(format!("TCP flags {x:#x}")),
                }
            }
            p => errs.push(format!("unexpected IP protocol {p}")),
        }
        (out, errs)
    }
}

/// Any frame for the guest that the stack must ignore (an IPv6 multicast, say).
pub fn noise_frame(guest_mac: [u8; 6]) -> Vec<u8> {
    let mut f = vec![0x33, 0x33, 0, 0, 0, 1];
    f.extend_from_slice(&GW_MAC);
    f.extend_from_slice(&[0x86, 0xdd]);
    f.resize(60, 0);
    let _ = guest_mac;
    f
}

pub fn tcp_to_guest(
    guest_mac: [u8; 6],
    seq: u32,
    ack: u32,
    flags: u8,
    sport: u16,
    dport: u16,
) -> Vec<u8> {
    tcp_frame(
        guest_mac, GW_MAC, ENDPOINT, LEASE_IP, sport, dport, seq, ack, flags,
    )
}
