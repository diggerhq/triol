//! Host-side model of an ENA device plus a fake VPC (DHCP server, gateway ARP, a TCP
//! endpoint), for testing the driver without EC2.
//!
//! The device side is written from the same reading of the public ENA interface as the
//! driver, but as a consumer: it checks every descriptor the driver writes (phase, flags,
//! lengths, addresses, request ids) and records violations instead of trusting them. The
//! VPC side builds and checks its own frames with its own checksum code; it shares nothing
//! with `tirol_ena::net`. What the model cannot catch is a field position both sides read
//! the same wrong way; only a real ENA can.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::fmt;
use tirol_ena::platform::{Platform, PlatformError};
use tirol_ena::regs::*;

pub const MEM_BASE: u64 = 0x1_0000_0000; // above 4 GiB: the high address bits matter
const MEM_SIZE: usize = 4 << 20;
const SQ_DB_BASE: u32 = 0x2000;
const CQ_UNMASK_BASE: u32 = 0x3000;

pub const GUEST_MAC: [u8; 6] = [0x02, 0x1e, 0xc3, 0x00, 0x00, 0x01];
pub const GW_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0xfe];
pub const GW_IP: [u8; 4] = [172, 31, 0, 1];
pub const DNS_IP: [u8; 4] = [172, 31, 0, 2];
pub const GUEST_IP: [u8; 4] = [172, 31, 5, 9];
pub const MASK: [u8; 4] = [255, 255, 240, 0];
pub const ENDPOINT: [u8; 4] = [203, 0, 113, 10];
pub const ENDPOINT_PORT: u16 = 443;
pub const PEER_ISN: u32 = 0x5eed_0001;

#[derive(Clone)]
pub struct Config {
    pub device_id: u16,
    pub msix: u16,
    pub max_mtu: u32,
    /// Refuse host-memory placement SQs (as a device that requires LLQ would).
    pub llq_only: bool,
    /// Never complete admin commands.
    pub admin_stall: bool,
    /// Before completing the Nth admin command, post a completion with an unknown id.
    pub spurious_acq_at: Option<usize>,
    /// Endpoint answers SYN with RST.
    pub refuse_tcp: bool,
    /// Keep-alive AENQ period.
    pub keep_alive_us: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            device_id: 0xec20,
            msix: 3,
            max_mtu: 9001,
            llq_only: false,
            admin_stall: false,
            spurious_acq_at: None,
            refuse_tcp: false,
            keep_alive_us: 1_000_000,
        }
    }
}

/// Something the test asks the device to do at a point in the frame stream.
pub enum Inject {
    /// Write an RX completion with these fields, consuming the next posted RX descriptor.
    RxCdesc {
        req_id: Option<u16>,
        len: u16,
        first: bool,
        last: bool,
    },
    /// Post an AENQ event of this group.
    Aenq(u16),
    /// Post an ACQ entry with this command id outside any command.
    Acq(u16),
    /// Deliver this raw frame.
    Frame(Vec<u8>),
}

struct Cq {
    base: u64,
    depth: u32,
    entry: usize,
    tail: u32,
    msix: u32,
    armed: bool,
}

struct Sq {
    tx: bool,
    base: u64,
    depth: u32,
    cq: usize,
    head: u32,
    tail: u32,
}

#[derive(Default)]
pub struct Vpc {
    offered: bool,
    pub acked: bool,
    pub syn_seen: u32,
    pub established: bool,
    pub rst_seen: bool,
    pub arp_replies: u32,
    syn_seq: u32,
}

pub struct Model {
    pub cfg: Config,
    mem: Vec<u8>,
    next: u64,
    enabled: bool,
    msix_on: u16,
    dev_sts: u32,
    intr_mask: u32,
    aq_base: u64,
    aq_depth: u32,
    aq_head: u32,
    acq_base: u64,
    acq_depth: u32,
    acq_tail: u32,
    aenq_base: u64,
    aenq_depth: u32,
    aenq_tail: u32,
    aenq_head_db: u32,
    link_sent: bool,
    admin_count: usize,
    cqs: Vec<Cq>,
    sqs: Vec<Sq>,
    mtu: u32,
    aenq_enabled: u32,
    pub now_us: u64,
    next_keep_alive: u64,
    pub serial: Vec<String>,
    pub violations: Vec<String>,
    pub irqs: VecDeque<u32>,
    pub admin_ops: Vec<(u8, u8)>,
    pub vpc: Vpc,
    rx_pending: VecDeque<Vec<u8>>,
    pub inject: VecDeque<Inject>,
    /// Inject items fire only after this many frames have been delivered.
    pub inject_after_frames: usize,
    pub frames_delivered: usize,
    pub frames_sent: Vec<Vec<u8>>,
}

impl Model {
    pub fn new(cfg: Config) -> Self {
        Model {
            cfg,
            mem: vec![0; MEM_SIZE],
            next: MEM_BASE,
            enabled: false,
            msix_on: 0,
            dev_sts: DEV_STS_READY,
            intr_mask: 1,
            aq_base: 0,
            aq_depth: 0,
            aq_head: 0,
            acq_base: 0,
            acq_depth: 0,
            acq_tail: 0,
            aenq_base: 0,
            aenq_depth: 0,
            aenq_tail: 0,
            aenq_head_db: 0,
            link_sent: false,
            admin_count: 0,
            cqs: Vec::new(),
            sqs: Vec::new(),
            mtu: 9001,
            aenq_enabled: 0,
            now_us: 0,
            next_keep_alive: 0,
            serial: Vec::new(),
            violations: Vec::new(),
            irqs: VecDeque::new(),
            admin_ops: Vec::new(),
            vpc: Vpc::default(),
            rx_pending: VecDeque::new(),
            inject: VecDeque::new(),
            inject_after_frames: 0,
            frames_delivered: 0,
            frames_sent: Vec::new(),
        }
    }

    fn bad(&mut self, s: String) {
        self.violations.push(s);
    }

    fn mem_range(&mut self, addr: u64, len: usize) -> Option<usize> {
        if addr < MEM_BASE || addr - MEM_BASE + len as u64 > MEM_SIZE as u64 {
            self.bad(format!("DMA outside memory: {addr:#x}+{len}"));
            return None;
        }
        Some((addr - MEM_BASE) as usize)
    }
    fn rd(&mut self, addr: u64, len: usize) -> Vec<u8> {
        match self.mem_range(addr, len) {
            Some(o) => self.mem[o..o + len].to_vec(),
            None => vec![0; len],
        }
    }
    fn wr(&mut self, addr: u64, data: &[u8]) {
        if let Some(o) = self.mem_range(addr, data.len()) {
            self.mem[o..o + data.len()].copy_from_slice(data);
        }
    }

    fn reset(&mut self) {
        self.aq_head = 0;
        self.acq_tail = 0;
        self.aenq_tail = 0;
        self.aenq_head_db = 0;
        self.link_sent = false;
        self.cqs.clear();
        self.sqs.clear();
        self.intr_mask = 1;
    }

    // ---- admin ----

    fn complete(&mut self, id: u16, status: u8, body: &[u8]) {
        if self.acq_depth == 0 {
            return;
        }
        let mut c = [0u8; ACQ_ENTRY];
        c[0..2].copy_from_slice(&id.to_le_bytes());
        c[2] = status;
        c[3] = phase_for(self.acq_tail, self.acq_depth) as u8;
        c[8..8 + body.len()].copy_from_slice(body);
        let a = self.acq_base + (self.acq_tail % self.acq_depth) as u64 * ACQ_ENTRY as u64;
        self.wr(a, &c);
        self.acq_tail += 1;
        if self.intr_mask == 0 {
            self.irqs.push_back(0);
        }
    }

    fn run_admin(&mut self, db: u32) {
        while self.aq_head != db {
            let a = self.aq_base + (self.aq_head % self.aq_depth) as u64 * AQ_ENTRY as u64;
            let cmd = self.rd(a, AQ_ENTRY);
            if (cmd[3] & 1 != 0) != phase_for(self.aq_head, self.aq_depth) {
                self.bad(format!("AQ entry {} has the wrong phase", self.aq_head));
            }
            self.aq_head += 1;
            if self.cfg.admin_stall {
                continue;
            }
            let id = le16(&cmd, 0) & 0xfff;
            if Some(self.admin_count) == self.cfg.spurious_acq_at {
                self.complete((id + 0x400) & 0xfff, 0, &[]);
            }
            self.admin_count += 1;
            let (status, body) = self.admin(&cmd);
            self.admin_ops.push((cmd[2], status));
            self.complete(id, status, &body);
        }
    }

    fn admin(&mut self, c: &[u8]) -> (u8, Vec<u8>) {
        let mut r = vec![0u8; 56];
        match c[2] {
            OP_GET_FEATURE => match c[17] {
                FEAT_DEVICE_ATTRIBUTES => {
                    let sup = feature_bit(FEAT_DEVICE_ATTRIBUTES)
                        | feature_bit(FEAT_MAX_QUEUES_NUM)
                        | feature_bit(FEAT_LLQ)
                        | feature_bit(FEAT_MTU)
                        | feature_bit(FEAT_AENQ_CONFIG);
                    put32(&mut r, 0, 0); // impl id
                    put32(&mut r, 4, 0x0000_0201);
                    put32(&mut r, 8, sup);
                    put32(&mut r, 16, 48);
                    put32(&mut r, 20, 48);
                    r[24..30].copy_from_slice(&GUEST_MAC);
                    put32(&mut r, 32, self.cfg.max_mtu);
                    (0, r)
                }
                FEAT_AENQ_CONFIG => {
                    put32(&mut r, 0, 0x1f);
                    put32(&mut r, 4, self.aenq_enabled);
                    (0, r)
                }
                _ => (3, r),
            },
            OP_SET_FEATURE => match c[17] {
                FEAT_AENQ_CONFIG => {
                    self.aenq_enabled = le32(c, 24);
                    if self.aenq_enabled & !0x1f != 0 {
                        return (5, r);
                    }
                    (0, r)
                }
                FEAT_MTU => {
                    let m = le32(c, 20);
                    if m < 68 || m > self.cfg.max_mtu {
                        return (5, r);
                    }
                    self.mtu = m;
                    (0, r)
                }
                _ => (3, r),
            },
            OP_CREATE_CQ => {
                let words = (c[5] & 0x1f) as usize;
                let depth = le16(c, 6) as u32;
                let msix = le32(c, 8);
                let base = get_addr(c, 12);
                if c[4] & (1 << 5) == 0
                    || !(words == 2 || words == 4)
                    || !depth.is_power_of_two()
                    || msix >= self.msix_on as u32
                {
                    self.bad(format!(
                        "bad CREATE_CQ words={words} depth={depth} msix={msix} caps={:#x}",
                        c[4]
                    ));
                    return (5, r);
                }
                let idx = self.cqs.len() as u16;
                self.cqs.push(Cq {
                    base,
                    depth,
                    entry: words * 4,
                    tail: 0,
                    msix,
                    armed: false,
                });
                put16(&mut r, 0, idx);
                put16(&mut r, 2, depth as u16);
                put32(&mut r, 12, CQ_UNMASK_BASE + idx as u32 * 4);
                (0, r)
            }
            OP_CREATE_SQ => {
                let dir = c[4] >> 5;
                let placement = c[6] & 0xf;
                let policy = (c[6] >> 4) & 7;
                let cq = le16(c, 8) as usize;
                let depth = le16(c, 10) as u32;
                let base = get_addr(c, 12);
                if self.cfg.llq_only && placement == PLACEMENT_HOST {
                    return (5, r);
                }
                let tx = dir == SQ_DIR_TX;
                let want_entry = if tx { TX_CDESC } else { RX_CDESC };
                if !(tx || dir == SQ_DIR_RX)
                    || placement != PLACEMENT_HOST
                    || policy != COMPLETION_DESC
                    || c[7] & 1 == 0
                    || cq >= self.cqs.len()
                    || self.cqs[cq].entry != want_entry
                    || !depth.is_power_of_two()
                {
                    self.bad(format!(
                        "bad CREATE_SQ dir={dir} placement={placement} policy={policy} cq={cq}"
                    ));
                    return (5, r);
                }
                let idx = self.sqs.len() as u16;
                self.sqs.push(Sq {
                    tx,
                    base,
                    depth,
                    cq,
                    head: 0,
                    tail: 0,
                });
                put16(&mut r, 0, idx);
                put32(&mut r, 4, SQ_DB_BASE + idx as u32 * 4);
                (0, r)
            }
            _ => (2, r),
        }
    }

    // ---- AENQ ----

    fn aenq(&mut self, group: u16, data0: u32) -> bool {
        if self.aenq_depth == 0 || self.aenq_tail >= self.aenq_head_db {
            return false;
        }
        let mut e = [0u8; AENQ_ENTRY];
        e[0..2].copy_from_slice(&group.to_le_bytes());
        e[4] = phase_for(self.aenq_tail, self.aenq_depth) as u8;
        e[8..16].copy_from_slice(&self.now_us.to_le_bytes());
        e[16..20].copy_from_slice(&data0.to_le_bytes());
        let a = self.aenq_base + (self.aenq_tail % self.aenq_depth) as u64 * AENQ_ENTRY as u64;
        self.wr(a, &e);
        self.aenq_tail += 1;
        if self.intr_mask == 0 {
            self.irqs.push_back(0);
        }
        true
    }

    // ---- I/O ----

    fn cq_post(&mut self, cq: usize, entry: &[u8]) {
        let (a, msix, armed) = {
            let q = &mut self.cqs[cq];
            let a = q.base + (q.tail % q.depth) as u64 * q.entry as u64;
            q.tail += 1;
            let armed = q.armed;
            q.armed = false;
            (a, q.msix, armed)
        };
        self.wr(a, entry);
        if armed {
            self.irqs.push_back(msix);
        }
    }

    fn run_tx(&mut self, sq: usize) {
        while self.sqs[sq].head != self.sqs[sq].tail {
            let (base, depth, head, cq) = {
                let q = &self.sqs[sq];
                (q.base, q.depth, q.head, q.cq)
            };
            let d = self.rd(base + (head % depth) as u64 * TX_DESC as u64, TX_DESC);
            self.sqs[sq].head += 1;
            let lc = le32(&d, 0);
            let len = (lc & 0xffff) as usize;
            let req = ((le32(&d, 4) >> 22) & 0x3ff) as u16 | ((((lc >> 16) & 0xff) as u16) << 10);
            let addr = le32(&d, 8) as u64 | ((le32(&d, 12) as u64 & 0xffff) << 32);
            if (lc & TX_PHASE != 0) != phase_for(head, depth) {
                self.bad(format!("TX desc {head} wrong phase"));
            }
            if lc & TX_FIRST == 0
                || lc & TX_LAST == 0
                || lc & TX_COMP_REQ == 0
                || len == 0
                || len as u32 > self.mtu + 14
                || req as u32 >= depth
            {
                self.bad(format!("bad TX desc {head}: len_ctrl {lc:#x} req {req}"));
            }
            let frame = self.rd(addr, len);
            let mut c = [0u8; TX_CDESC];
            c[0..2].copy_from_slice(&req.to_le_bytes());
            c[3] = phase_for(self.cqs[cq].tail, self.cqs[cq].depth) as u8;
            c[6..8].copy_from_slice(&(self.sqs[sq].head as u16).to_le_bytes());
            self.cq_post(cq, &c);
            self.frames_sent.push(frame.clone());
            let replies = self.vpc_input(&frame);
            self.rx_pending.extend(replies);
        }
    }

    fn rx_sq(&self) -> Option<usize> {
        self.sqs.iter().position(|q| !q.tx)
    }

    /// Consume the next posted RX descriptor; returns (req_id, buffer, buffer length).
    fn take_rx_desc(&mut self) -> Option<(u16, u64, usize)> {
        let sq = self.rx_sq()?;
        let q = &self.sqs[sq];
        if q.head == q.tail {
            return None;
        }
        let (base, depth, head) = (q.base, q.depth, q.head);
        let d = self.rd(base + (head % depth) as u64 * RX_DESC as u64, RX_DESC);
        self.sqs[sq].head += 1;
        if (d[3] & RX_PHASE != 0) != phase_for(head, depth) {
            self.bad(format!("RX desc {head} wrong phase"));
        }
        if d[3] & RX_FIRST == 0 || d[3] & RX_LAST == 0 || le16(&d, 0) == 0 {
            self.bad(format!(
                "bad RX desc {head}: ctrl {:#x} len {}",
                d[3],
                le16(&d, 0)
            ));
        }
        Some((le16(&d, 4), get_addr(&d, 8), le16(&d, 0) as usize))
    }

    fn rx_cdesc(&mut self, req: u16, len: u16, first: bool, last: bool) {
        let sq = self.rx_sq().unwrap();
        let cq = self.sqs[sq].cq;
        let mut c = [0u8; RX_CDESC];
        let mut st = 0u32;
        if phase_for(self.cqs[cq].tail, self.cqs[cq].depth) {
            st |= RXC_PHASE;
        }
        if first {
            st |= RXC_FIRST;
        }
        if last {
            st |= RXC_LAST;
        }
        put32(&mut c, 0, st);
        put16(&mut c, 4, len);
        put16(&mut c, 6, req);
        self.cq_post(cq, &c);
    }

    fn deliver(&mut self, frame: &[u8]) -> bool {
        let Some((req, addr, blen)) = self.take_rx_desc() else {
            return false;
        };
        if frame.len() > blen {
            self.bad(format!("RX buffer {blen} too small for {}", frame.len()));
        }
        self.wr(addr, frame);
        self.rx_cdesc(req, frame.len() as u16, true, true);
        self.frames_delivered += 1;
        true
    }

    fn pump(&mut self) {
        if self.aenq_depth != 0 && self.aenq_head_db != 0 {
            if !self.link_sent && self.aenq(AENQ_LINK_CHANGE, 1) {
                self.link_sent = true;
            }
            if self.now_us >= self.next_keep_alive && self.aenq(AENQ_KEEP_ALIVE, 0) {
                self.next_keep_alive = self.now_us + self.cfg.keep_alive_us;
            }
        }
        if self.rx_sq().is_none() {
            return;
        }
        while self.frames_delivered >= self.inject_after_frames {
            let Some(i) = self.inject.pop_front() else {
                break;
            };
            match i {
                Inject::RxCdesc {
                    req_id,
                    len,
                    first,
                    last,
                } => {
                    let Some((real, _, _)) = self.take_rx_desc() else {
                        self.inject.push_front(Inject::RxCdesc {
                            req_id,
                            len,
                            first,
                            last,
                        });
                        break;
                    };
                    self.rx_cdesc(req_id.unwrap_or(real), len, first, last);
                }
                Inject::Aenq(g) => {
                    self.aenq(g, 0);
                }
                Inject::Acq(id) => self.complete(id, 0, &[]),
                Inject::Frame(f) => self.rx_pending.push_back(f),
            }
        }
        while let Some(f) = self.rx_pending.pop_front() {
            if !self.deliver(&f) {
                self.rx_pending.push_front(f);
                break;
            }
            if self.frames_delivered == self.inject_after_frames && !self.inject.is_empty() {
                // Let the next pump place injections between frames.
                break;
            }
        }
    }

    // ---- VPC ----

    fn vpc_input(&mut self, f: &[u8]) -> Vec<Vec<u8>> {
        if f.len() < 14 || f[6..12] != GUEST_MAC {
            self.bad("frame with a foreign source MAC".into());
            return vec![];
        }
        match u16::from_be_bytes([f[12], f[13]]) {
            0x0806 => self.vpc_arp(&f[14..]),
            0x0800 => self.vpc_ip(f),
            0x88b5 => vec![], // local experimental ethertype: test traffic, discarded
            t => {
                self.bad(format!("unexpected ethertype {t:#x}"));
                vec![]
            }
        }
    }

    fn vpc_arp(&mut self, a: &[u8]) -> Vec<Vec<u8>> {
        if a.len() < 28 || a[0..8] != [0, 1, 8, 0, 6, 4, 0, 1] {
            if a.len() >= 8 && a[7] == 2 {
                self.vpc.arp_replies += 1;
                return vec![];
            }
            self.bad("malformed ARP from guest".into());
            return vec![];
        }
        let tpa: [u8; 4] = a[24..28].try_into().unwrap();
        if tpa != GW_IP {
            return vec![];
        }
        let mut r = Vec::new();
        r.extend_from_slice(&GUEST_MAC);
        r.extend_from_slice(&GW_MAC);
        r.extend_from_slice(&[0x08, 0x06, 0, 1, 8, 0, 6, 4, 0, 2]);
        r.extend_from_slice(&GW_MAC);
        r.extend_from_slice(&GW_IP);
        r.extend_from_slice(&a[8..14]);
        r.extend_from_slice(&a[14..18]);
        vec![r]
    }

    fn vpc_ip(&mut self, f: &[u8]) -> Vec<Vec<u8>> {
        let p = &f[14..];
        if p.len() < 20 || p[0] != 0x45 || sum(&p[..20], 0) != 0xffff {
            self.bad("bad IPv4 header from guest".into());
            return vec![];
        }
        let tot = u16::from_be_bytes([p[2], p[3]]) as usize;
        if tot > p.len() || tot < 20 {
            self.bad("bad IPv4 length from guest".into());
            return vec![];
        }
        let src: [u8; 4] = p[12..16].try_into().unwrap();
        let dst: [u8; 4] = p[16..20].try_into().unwrap();
        let l4 = &p[20..tot];
        match p[9] {
            17 => {
                if l4.len() < 8 {
                    self.bad("short UDP".into());
                    return vec![];
                }
                let ck = u16::from_be_bytes([l4[6], l4[7]]);
                if ck != 0 && sum(l4, pseudo_sum(src, dst, 17, l4.len())) != 0xffff {
                    self.bad("bad UDP checksum from guest".into());
                }
                if u16::from_be_bytes([l4[2], l4[3]]) == 67 {
                    return self.vpc_dhcp(&l4[8..]);
                }
                vec![]
            }
            6 => {
                if sum(l4, pseudo_sum(src, dst, 6, l4.len())) != 0xffff {
                    self.bad("bad TCP checksum from guest".into());
                    return vec![];
                }
                if f[0..6] != GW_MAC {
                    self.bad("TCP not sent to the gateway MAC".into());
                }
                self.vpc_tcp(src, dst, l4)
            }
            x => {
                self.bad(format!("unexpected IP protocol {x}"));
                vec![]
            }
        }
    }

    fn vpc_dhcp(&mut self, b: &[u8]) -> Vec<Vec<u8>> {
        if b.len() < 240 || b[0] != 1 || b[236..240] != [99, 130, 83, 99] || b[28..34] != GUEST_MAC
        {
            self.bad("malformed DHCP request".into());
            return vec![];
        }
        let xid = &b[4..8];
        let mut ty = 0;
        let mut req_ip = None;
        let mut sid = None;
        let mut o = 240;
        while o < b.len() && b[o] != 255 {
            if b[o] == 0 {
                o += 1;
                continue;
            }
            let (c, l) = (b[o], b[o + 1] as usize);
            let v = &b[o + 2..o + 2 + l];
            match c {
                53 => ty = v[0],
                50 => req_ip = Some([v[0], v[1], v[2], v[3]]),
                54 => sid = Some([v[0], v[1], v[2], v[3]]),
                _ => {}
            }
            o += 2 + l;
        }
        let reply = match ty {
            1 => {
                self.vpc.offered = true;
                2
            }
            3 if self.vpc.offered && req_ip == Some(GUEST_IP) && sid == Some(GW_IP) => {
                self.vpc.acked = true;
                5
            }
            3 => 6,
            _ => {
                self.bad(format!("unexpected DHCP type {ty}"));
                return vec![];
            }
        };
        let mut d = vec![0u8; 240];
        d[0] = 2;
        d[1] = 1;
        d[2] = 6;
        d[4..8].copy_from_slice(xid);
        d[10] = 0x80;
        if reply != 6 {
            d[16..20].copy_from_slice(&GUEST_IP);
        }
        d[20..24].copy_from_slice(&GW_IP);
        d[28..34].copy_from_slice(&GUEST_MAC);
        d[236..240].copy_from_slice(&[99, 130, 83, 99]);
        d.extend_from_slice(&[53, 1, reply, 54, 4]);
        d.extend_from_slice(&GW_IP);
        if reply != 6 {
            d.extend_from_slice(&[51, 4, 0, 0, 0x0e, 0x10, 1, 4]);
            d.extend_from_slice(&MASK);
            d.extend_from_slice(&[3, 4]);
            d.extend_from_slice(&GW_IP);
            d.extend_from_slice(&[6, 4]);
            d.extend_from_slice(&DNS_IP);
        }
        d.push(255);
        vec![udp_frame(GW_MAC, [0xff; 6], GW_IP, [255; 4], 67, 68, &d)]
    }

    fn vpc_tcp(&mut self, src: [u8; 4], dst: [u8; 4], t: &[u8]) -> Vec<Vec<u8>> {
        if dst != ENDPOINT || src != GUEST_IP || u16::from_be_bytes([t[2], t[3]]) != ENDPOINT_PORT {
            self.bad("TCP to an unexpected destination".into());
            return vec![];
        }
        let sport = u16::from_be_bytes([t[0], t[1]]);
        let seq = u32::from_be_bytes(t[4..8].try_into().unwrap());
        let ack = u32::from_be_bytes(t[8..12].try_into().unwrap());
        let fl = t[13];
        if fl == 0x02 {
            self.vpc.syn_seen += 1;
            self.vpc.syn_seq = seq;
            let (flags, s, a) = if self.cfg.refuse_tcp {
                (0x14, 0, seq.wrapping_add(1))
            } else {
                (0x12, PEER_ISN, seq.wrapping_add(1))
            };
            return vec![tcp_frame(
                ENDPOINT,
                GUEST_IP,
                ENDPOINT_PORT,
                sport,
                s,
                a,
                flags,
            )];
        }
        if fl == 0x10 && seq == self.vpc.syn_seq.wrapping_add(1) && ack == PEER_ISN.wrapping_add(1)
        {
            self.vpc.established = true;
        } else if fl & 0x04 != 0 {
            self.vpc.rst_seen = true;
        } else {
            self.bad(format!(
                "unexpected TCP segment flags {fl:#x} seq {seq:#x} ack {ack:#x}"
            ));
        }
        vec![]
    }
}

fn sum(d: &[u8], init: u32) -> u16 {
    let mut s = init;
    for c in d.chunks(2) {
        s += if c.len() == 2 {
            u16::from_be_bytes([c[0], c[1]]) as u32
        } else {
            (c[0] as u32) << 8
        };
    }
    while s > 0xffff {
        s = (s >> 16) + (s & 0xffff);
    }
    s as u16
}
fn pseudo_sum(s: [u8; 4], d: [u8; 4], proto: u8, len: usize) -> u32 {
    let mut v = proto as u32 + len as u32;
    for a in [s, d] {
        v += u16::from_be_bytes([a[0], a[1]]) as u32 + u16::from_be_bytes([a[2], a[3]]) as u32;
    }
    v
}

pub fn ip_packet(
    smac: [u8; 6],
    dmac: [u8; 6],
    src: [u8; 4],
    dst: [u8; 4],
    proto: u8,
    l4: &[u8],
) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&dmac);
    f.extend_from_slice(&smac);
    f.extend_from_slice(&[8, 0]);
    let mut h = vec![0x45, 0];
    h.extend_from_slice(&((20 + l4.len()) as u16).to_be_bytes());
    h.extend_from_slice(&[0, 0, 0x40, 0, 64, proto, 0, 0]);
    h.extend_from_slice(&src);
    h.extend_from_slice(&dst);
    let c = !sum(&h, 0);
    h[10..12].copy_from_slice(&c.to_be_bytes());
    f.extend_from_slice(&h);
    f.extend_from_slice(l4);
    f
}

pub fn udp_frame(
    smac: [u8; 6],
    dmac: [u8; 6],
    src: [u8; 4],
    dst: [u8; 4],
    sp: u16,
    dp: u16,
    data: &[u8],
) -> Vec<u8> {
    let mut u = Vec::new();
    u.extend_from_slice(&sp.to_be_bytes());
    u.extend_from_slice(&dp.to_be_bytes());
    u.extend_from_slice(&((8 + data.len()) as u16).to_be_bytes());
    u.extend_from_slice(&[0, 0]);
    u.extend_from_slice(data);
    let c = !sum(&u, pseudo_sum(src, dst, 17, u.len()));
    u[6..8].copy_from_slice(&(if c == 0 { 0xffff } else { c }).to_be_bytes());
    ip_packet(smac, dmac, src, dst, 17, &u)
}

pub fn tcp_frame(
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
    t.extend_from_slice(&[0x50, flags, 0xff, 0xff, 0, 0, 0, 0]);
    let c = !sum(&t, pseudo_sum(src, dst, 6, t.len()));
    t[16..18].copy_from_slice(&c.to_be_bytes());
    ip_packet(GW_MAC, GUEST_MAC, src, dst, 6, &t)
}

impl Platform for Model {
    fn pci_ids(&self) -> (u16, u16) {
        (PCI_VENDOR_AMAZON, self.cfg.device_id)
    }
    fn pci_enable(&mut self) {
        self.enabled = true;
    }
    fn msix_enable(&mut self, vectors: u16) -> Result<u16, PlatformError> {
        if self.cfg.msix == 0 {
            return Err(PlatformError::NoMsix);
        }
        self.msix_on = vectors.min(self.cfg.msix);
        Ok(self.msix_on)
    }
    fn read32(&mut self, off: u32) -> u32 {
        if !self.enabled {
            self.bad(format!("BAR0 read {off:#x} before enable"));
        }
        match off {
            REG_VERSION => 0x0000_0002,
            REG_CONTROLLER_VERSION => 0x0001_0000,
            REG_CAPS => (1 << 0) | (5 << 1) | (48 << 8),
            REG_DEV_STS => self.dev_sts,
            _ => 0,
        }
    }
    fn write32(&mut self, off: u32, val: u32) {
        if !self.enabled {
            self.bad(format!("BAR0 write {off:#x} before enable"));
        }
        match off {
            REG_DEV_CTL => {
                if val & DEV_CTL_RESET != 0 {
                    self.dev_sts = DEV_STS_RESET_IN_PROGRESS;
                    self.reset();
                } else if self.dev_sts & DEV_STS_RESET_IN_PROGRESS != 0 {
                    self.dev_sts = DEV_STS_READY;
                }
            }
            REG_AQ_BASE_LO => self.aq_base = (self.aq_base & !0xffff_ffff) | val as u64,
            REG_AQ_BASE_HI => self.aq_base = (self.aq_base & 0xffff_ffff) | ((val as u64) << 32),
            REG_AQ_CAPS => {
                self.aq_depth = val & 0xffff;
                if val >> 16 != AQ_ENTRY as u32 {
                    self.bad("AQ entry size".into());
                }
            }
            REG_ACQ_BASE_LO => self.acq_base = (self.acq_base & !0xffff_ffff) | val as u64,
            REG_ACQ_BASE_HI => self.acq_base = (self.acq_base & 0xffff_ffff) | ((val as u64) << 32),
            REG_ACQ_CAPS => self.acq_depth = val & 0xffff,
            REG_AENQ_BASE_LO => self.aenq_base = (self.aenq_base & !0xffff_ffff) | val as u64,
            REG_AENQ_BASE_HI => {
                self.aenq_base = (self.aenq_base & 0xffff_ffff) | ((val as u64) << 32)
            }
            REG_AENQ_CAPS => self.aenq_depth = val & 0xffff,
            REG_AENQ_HEAD_DB => {
                if val < self.aenq_tail || val > self.aenq_tail + self.aenq_depth {
                    self.bad(format!(
                        "AENQ head doorbell {val} with device tail {}",
                        self.aenq_tail
                    ));
                }
                self.aenq_head_db = val;
            }
            REG_INTR_MASK => self.intr_mask = val,
            REG_AQ_DB => {
                if self.dev_sts & DEV_STS_READY == 0 {
                    self.bad("AQ doorbell while not ready".into());
                }
                self.run_admin(val);
            }
            o if (SQ_DB_BASE..SQ_DB_BASE + 0x100).contains(&o) => {
                let i = ((o - SQ_DB_BASE) / 4) as usize;
                if i >= self.sqs.len() {
                    self.bad(format!("doorbell for missing SQ {i}"));
                    return;
                }
                let q = &self.sqs[i];
                if val.wrapping_sub(q.head) > q.depth {
                    self.bad(format!("SQ {i} doorbell {val} overruns head {}", q.head));
                }
                self.sqs[i].tail = val;
                if self.sqs[i].tx {
                    self.run_tx(i);
                }
                self.pump();
            }
            o if (CQ_UNMASK_BASE..CQ_UNMASK_BASE + 0x100).contains(&o) => {
                let i = ((o - CQ_UNMASK_BASE) / 4) as usize;
                if i < self.cqs.len() && val & INTR_UNMASK != 0 {
                    self.cqs[i].armed = true;
                }
            }
            o => self.bad(format!("write to unknown register {o:#x}")),
        }
    }
    fn dma_alloc(&mut self, len: usize, align: usize) -> Result<u64, PlatformError> {
        let a = self.next.div_ceil(align as u64) * align as u64;
        if a + len as u64 > MEM_BASE + MEM_SIZE as u64 {
            return Err(PlatformError::NoMemory);
        }
        self.next = a + len as u64;
        Ok(a)
    }
    fn dma_read(&mut self, addr: u64, buf: &mut [u8]) {
        let v = self.rd(addr, buf.len());
        buf.copy_from_slice(&v);
    }
    fn dma_write(&mut self, addr: u64, data: &[u8]) {
        self.wr(addr, data);
    }
    fn delay_us(&mut self, us: u32) {
        self.now_us += us as u64;
        self.pump();
    }
    fn log(&mut self, args: fmt::Arguments<'_>) {
        let line = format!("[{:>9.6}] {}", self.now_us as f64 / 1e6, args);
        self.serial.push(line);
    }
}
