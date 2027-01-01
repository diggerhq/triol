//! Host-side model of the Hyper-V side of VMBus, for tests only.
//!
//! Written separately from the driver: it does not use the driver's `abi` constants or ring
//! code, only the byte layouts from the public interface documents (see PROVENANCE.json),
//! restated here as literals. It plays the hypervisor (SMCCC UID, VP registers, PostMessage,
//! SignalEvent, SynIC message delivery) and the VMBus host (versions, offers, GPADLs, open,
//! close, an echo service on every open channel). Hooks let tests inject faults.
#![allow(dead_code)]

use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::collections::{BTreeMap, VecDeque};
use tirol_vmbus::{Platform, Region};

pub const PAGE: usize = 4096;
const GPA_BASE: u64 = 0x8_0000_0000;

// Status codes (TLFS).
const OK: u64 = 0;
const INVALID_CODE: u64 = 2;
const INVALID_INPUT: u64 = 3;
const INVALID_PARAMETER: u64 = 5;
const ACCESS_DENIED: u64 = 6;
const INSUFFICIENT_BUFFERS: u64 = 0x13;

pub const HYPERV_UID: [u32; 4] = [0x4d32_ba58, 0xcd24_4764, 0x8eef_6c75, 0x1659_7024];

pub fn parse_guid(s: &str) -> [u8; 16] {
    let h: String = s.chars().filter(|c| *c != '-').collect();
    assert_eq!(h.len(), 32, "guid {s}");
    let byte = |i: usize| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
    let mut g = [0u8; 16];
    // Data1 (4 bytes), Data2, Data3 little-endian; Data4 as written.
    for (dst, src) in [
        (0, 3),
        (1, 2),
        (2, 1),
        (3, 0),
        (4, 5),
        (5, 4),
        (6, 7),
        (7, 6),
    ] {
        g[dst] = byte(src);
    }
    for (i, b) in g.iter_mut().enumerate().skip(8) {
        *b = byte(i);
    }
    g
}

#[derive(Clone, Debug)]
pub struct HostOffer {
    pub if_type: [u8; 16],
    pub instance: [u8; 16],
    pub relid: u32,
    pub conn: u32,
}

/// Offers from `vectors/azure-model-offers.txt`: `class type-guid instance-guid relid conn`.
pub fn vector_offers() -> Vec<(String, HostOffer)> {
    include_str!("../../vectors/azure-model-offers.txt")
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (
                f[0].to_string(),
                HostOffer {
                    if_type: parse_guid(f[1]),
                    instance: parse_guid(f[2]),
                    relid: f[3].parse().unwrap(),
                    conn: f[4].parse().unwrap(),
                },
            )
        })
        .collect()
}

struct Block {
    gpa: u64,
    ptr: *mut u8,
    len: usize,
}

struct Gpadl {
    relid: u32,
    byte_count: u32,
    pfns: Vec<u64>,
    expected: usize,
    next_body: u32,
}

struct Open {
    gpadl: u32,
    conn: u32,
    /// Pages of the guest-to-host ring (control page first) and of the host-to-guest ring.
    out_pages: Vec<u64>,
    in_pages: Vec<u64>,
}

#[derive(Default)]
pub struct Knobs {
    /// Versions (major<<16|minor) the host accepts.
    pub versions: Vec<u32>,
    pub msg_conn_id: u32,
    pub uid: [u32; 4],
    /// PostMessage answers INSUFFICIENT_BUFFERS this many times first.
    pub busy_posts: u32,
    /// Echo service on: answer each guest packet with a completion carrying its payload.
    pub echo: bool,
}

pub struct Model {
    blocks: Vec<Block>,
    next_gpa: u64,
    regs: BTreeMap<u32, u64>,
    queue: VecDeque<(u32, Vec<u8>)>,
    pub knobs: Knobs,
    pub offers: Vec<HostOffer>,
    connected: Option<u32>,
    gpadls: BTreeMap<u32, Gpadl>,
    opens: BTreeMap<u32, Open>,
    /// Every channel message type the guest posted, in order.
    pub posted: Vec<u32>,
    pub hypercalls: Vec<u64>,
    pub reg_writes: Vec<(u32, u64)>,
    pub eoms: u32,
    /// Problems the model saw in guest behaviour; tests assert this stays empty.
    pub violations: Vec<String>,
    pub echoed: u32,
    /// GPA_DIRECT packets the guest sent, as the host decoded them.
    pub gpa: Vec<GpaPacket>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpaPacket {
    pub trans_id: u64,
    pub flags: u16,
    pub byte_offset: u32,
    pub byte_count: u32,
    pub pfns: Vec<u64>,
    pub payload: Vec<u8>,
}

impl Drop for Model {
    fn drop(&mut self) {
        for b in &self.blocks {
            unsafe { dealloc(b.ptr, Layout::from_size_align(b.len, PAGE).unwrap()) };
        }
    }
}

fn rd32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn rd16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn rd64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

impl Model {
    pub fn azure() -> Model {
        Model {
            blocks: Vec::new(),
            next_gpa: GPA_BASE,
            regs: BTreeMap::new(),
            queue: VecDeque::new(),
            knobs: Knobs {
                versions: vec![0x5_0000, 0x5_0001, 0x5_0002, 0x5_0003],
                msg_conn_id: 4,
                uid: HYPERV_UID,
                busy_posts: 0,
                echo: true,
            },
            offers: vector_offers().into_iter().map(|(_, o)| o).collect(),
            connected: None,
            gpadls: BTreeMap::new(),
            opens: BTreeMap::new(),
            posted: Vec::new(),
            hypercalls: Vec::new(),
            reg_writes: Vec::new(),
            eoms: 0,
            violations: Vec::new(),
            echoed: 0,
            gpa: Vec::new(),
        }
    }

    // ---- guest physical memory -----------------------------------------------------------

    fn ptr(&self, gpa: u64, len: usize) -> Option<*mut u8> {
        self.blocks.iter().find_map(|b| {
            let end = b.gpa + b.len as u64;
            (gpa >= b.gpa && gpa + len as u64 <= end)
                .then(|| unsafe { b.ptr.add((gpa - b.gpa) as usize) })
        })
    }
    pub fn read(&self, gpa: u64, out: &mut [u8]) -> bool {
        match self.ptr(gpa, out.len()) {
            Some(p) => {
                for (i, b) in out.iter_mut().enumerate() {
                    *b = unsafe { p.add(i).read_volatile() };
                }
                true
            }
            None => false,
        }
    }
    pub fn write(&self, gpa: u64, src: &[u8]) -> bool {
        match self.ptr(gpa, src.len()) {
            Some(p) => {
                for (i, b) in src.iter().enumerate() {
                    unsafe { p.add(i).write_volatile(*b) };
                }
                true
            }
            None => false,
        }
    }
    fn r32(&self, gpa: u64) -> u32 {
        let mut b = [0; 4];
        assert!(self.read(gpa, &mut b));
        u32::from_le_bytes(b)
    }
    fn w32(&self, gpa: u64, v: u32) {
        assert!(self.write(gpa, &v.to_le_bytes()));
    }

    // ---- SynIC ---------------------------------------------------------------------------

    fn simp(&self) -> Option<u64> {
        let v = *self.regs.get(&0x000a_0013).unwrap_or(&0);
        (v & 1 == 1).then_some(v & !0xfff)
    }
    fn sint2_ready(&self) -> bool {
        let s = *self.regs.get(&0x000a_0002).unwrap_or(&(1 << 16));
        let c = *self.regs.get(&0x000a_0010).unwrap_or(&0);
        s & (1 << 16) == 0 && c & 1 == 1
    }

    /// Put the next queued message into the SINT2 slot if the slot is free.
    fn deliver(&mut self) {
        let Some(simp) = self.simp() else { return };
        if !self.sint2_ready() {
            return;
        }
        let slot = simp + 2 * 256;
        if self.r32(slot) != 0 {
            // Slot busy: tell the guest a message is pending so it signals EOM.
            if !self.queue.is_empty() {
                let mut f = [0u8; 1];
                self.read(slot + 5, &mut f);
                self.write(slot + 5, &[f[0] | 1]);
            }
            return;
        }
        let Some((kind, payload)) = self.queue.pop_front() else {
            return;
        };
        let mut m = [0u8; 256];
        m[4] = payload.len() as u8;
        m[5] = if self.queue.is_empty() { 0 } else { 1 };
        m[16..16 + payload.len()].copy_from_slice(&payload);
        self.write(slot + 4, &m[4..]);
        // Type last: it is what the guest polls.
        self.w32(slot, kind);
    }

    /// Queue a raw SynIC message for SINT2 (any type, any bytes).
    pub fn inject(&mut self, kind: u32, payload: &[u8]) {
        assert!(payload.len() <= 240);
        self.queue.push_back((kind, payload.to_vec()));
        self.deliver();
    }
    fn reply(&mut self, payload: Vec<u8>) {
        self.queue.push_back((1, payload));
    }

    // ---- VMBus host ----------------------------------------------------------------------

    fn chmsg(&mut self, conn: u32, b: &[u8]) -> u64 {
        if b.len() < 8 {
            return INVALID_PARAMETER;
        }
        let t = rd32(b, 0);
        self.posted.push(t);
        let expect_conn = if t == 14 { 4 } else { self.knobs.msg_conn_id };
        if conn != expect_conn {
            self.violations.push(format!(
                "chmsg {t} on connection {conn}, want {expect_conn}"
            ));
            return INVALID_PARAMETER;
        }
        if t != 14 && self.connected.is_none() {
            self.violations
                .push(format!("chmsg {t} before initiate-contact"));
            return OK;
        }
        match t {
            14 => {
                let v = rd32(b, 8);
                if b.len() < 40 || b[16] != 2 || b[17] != 0 {
                    self.violations.push("initiate-contact sint/vtl/len".into());
                }
                let (m1, m2) = (rd64(b, 24), rd64(b, 32));
                if m1 == 0
                    || m2 == 0
                    || m1 % PAGE as u64 != 0
                    || m2 % PAGE as u64 != 0
                    || self.ptr(m1, PAGE).is_none()
                    || self.ptr(m2, PAGE).is_none()
                {
                    self.violations.push("monitor pages".into());
                }
                let ok = self.knobs.versions.contains(&v);
                if ok {
                    self.connected = Some(v);
                }
                let mut r = vec![0u8; 16];
                r[0] = 15;
                r[8] = ok as u8;
                r[12..16].copy_from_slice(&self.knobs.msg_conn_id.to_le_bytes());
                self.reply(r);
            }
            3 => {
                for o in self.offers.clone() {
                    let mut r = vec![0u8; 196];
                    r[0] = 1;
                    r[8..24].copy_from_slice(&o.if_type);
                    r[24..40].copy_from_slice(&o.instance);
                    r[184..188].copy_from_slice(&o.relid.to_le_bytes());
                    r[188] = (o.relid % 64) as u8;
                    r[189] = 1;
                    r[190] = 1;
                    r[192..196].copy_from_slice(&o.conn.to_le_bytes());
                    self.reply(r);
                }
                let mut r = vec![0u8; 8];
                r[0] = 4;
                self.reply(r);
            }
            8 => {
                let (relid, gpadl) = (rd32(b, 8), rd32(b, 12));
                let (buflen, count, byte_count) = (rd16(b, 16) as usize, rd16(b, 18), rd32(b, 20));
                let total = (buflen - 8) / 8;
                let here = (b.len() - 28) / 8;
                if count != 1
                    || rd32(b, 24) != 0
                    || byte_count as usize != total * PAGE
                    || here > total
                {
                    self.violations.push(format!("gpadl header {gpadl}"));
                }
                if !self.offers.iter().any(|o| o.relid == relid) || self.gpadls.contains_key(&gpadl)
                {
                    self.violations.push(format!("gpadl {gpadl} relid {relid}"));
                }
                let pfns = (0..here).map(|i| rd64(b, 28 + 8 * i)).collect();
                self.gpadls.insert(
                    gpadl,
                    Gpadl {
                        relid,
                        byte_count,
                        pfns,
                        expected: total,
                        next_body: 0,
                    },
                );
                self.gpadl_maybe_done(gpadl);
            }
            9 => {
                let (num, gpadl) = (rd32(b, 8), rd32(b, 12));
                let n = (b.len() - 16) / 8;
                let Some(g) = self.gpadls.get_mut(&gpadl) else {
                    self.violations
                        .push(format!("gpadl body for unknown {gpadl}"));
                    return OK;
                };
                if num != g.next_body {
                    self.violations.push(format!("gpadl body order {num}"));
                }
                g.next_body += 1;
                for i in 0..n {
                    g.pfns.push(rd64(b, 16 + 8 * i));
                }
                self.gpadl_maybe_done(gpadl);
            }
            5 => {
                let (relid, openid, gpadl, off) =
                    (rd32(b, 8), rd32(b, 12), rd32(b, 16), rd32(b, 24) as usize);
                let mut status = 0u32;
                let conn = self
                    .offers
                    .iter()
                    .find(|o| o.relid == relid)
                    .map(|o| o.conn);
                match (conn, self.gpadls.get(&gpadl)) {
                    (Some(conn), Some(g))
                        if g.relid == relid
                            && off >= 2
                            && off + 2 <= g.pfns.len()
                            && !self.opens.contains_key(&relid) =>
                    {
                        let out_pages = g.pfns[..off].to_vec();
                        let in_pages = g.pfns[off..].to_vec();
                        self.opens.insert(
                            relid,
                            Open {
                                gpadl,
                                conn,
                                out_pages,
                                in_pages,
                            },
                        );
                    }
                    _ => {
                        self.violations
                            .push(format!("open relid {relid} gpadl {gpadl}"));
                        status = 0xc000_000d;
                    }
                }
                let mut r = vec![0u8; 20];
                r[0] = 6;
                r[8..12].copy_from_slice(&relid.to_le_bytes());
                r[12..16].copy_from_slice(&openid.to_le_bytes());
                r[16..20].copy_from_slice(&status.to_le_bytes());
                self.reply(r);
            }
            7 => {
                let relid = rd32(b, 8);
                if self.opens.remove(&relid).is_none() {
                    self.violations.push(format!("close of unopened {relid}"));
                }
            }
            11 => {
                let gpadl = rd32(b, 12);
                if self.opens.values().any(|o| o.gpadl == gpadl) {
                    self.violations
                        .push(format!("teardown of gpadl {gpadl} in use"));
                }
                self.gpadls.remove(&gpadl);
                let mut r = vec![0u8; 12];
                r[0] = 12;
                r[8..12].copy_from_slice(&gpadl.to_le_bytes());
                self.reply(r);
            }
            _ => self.violations.push(format!("unexpected guest chmsg {t}")),
        }
        OK
    }

    fn gpadl_maybe_done(&mut self, gpadl: u32) {
        let g = &self.gpadls[&gpadl];
        if g.pfns.len() < g.expected {
            return;
        }
        let bad = g.pfns.len() != g.expected
            || g.pfns
                .iter()
                .any(|p| self.ptr(p * PAGE as u64, PAGE).is_none());
        if bad {
            self.violations.push(format!("gpadl {gpadl} pfns"));
        }
        let mut r = vec![0u8; 20];
        r[0] = 10;
        r[8..12].copy_from_slice(&g.relid.to_le_bytes());
        r[12..16].copy_from_slice(&gpadl.to_le_bytes());
        r[16..20].copy_from_slice(&(if bad { 0xc000_0001u32 } else { 0 }).to_le_bytes());
        self.reply(r);
    }

    // ---- host view of a ring (page list, not assumed contiguous) --------------------------

    fn ring_addr(pages: &[u64], data_off: usize) -> u64 {
        let i = data_off / PAGE + 1;
        pages[i] * PAGE as u64 + (data_off % PAGE) as u64
    }
    fn ring_read(&self, pages: &[u64], mut pos: usize, out: &mut [u8]) {
        let size = (pages.len() - 1) * PAGE;
        for b in out.iter_mut() {
            let mut x = [0u8; 1];
            self.read(Self::ring_addr(pages, pos % size), &mut x);
            *b = x[0];
            pos += 1;
        }
    }
    fn ring_write(&self, pages: &[u64], mut pos: usize, src: &[u8]) {
        let size = (pages.len() - 1) * PAGE;
        for b in src {
            self.write(Self::ring_addr(pages, pos % size), &[*b]);
            pos += 1;
        }
    }

    /// Append a packet to the host-to-guest ring of `relid`.
    pub fn host_send(&mut self, relid: u32, kind: u16, trans_id: u64, payload: &[u8]) -> bool {
        let pages = self.opens[&relid].in_pages.clone();
        let ctl = pages[0] * PAGE as u64;
        let size = (pages.len() - 1) * PAGE;
        let (w, r) = (self.r32(ctl) as usize, self.r32(ctl + 4) as usize);
        let body = payload.len().div_ceil(8) * 8;
        let need = 16 + body + 8;
        let used = (w + size - r) % size;
        if size - used <= need {
            return false;
        }
        let mut p = vec![0u8; need];
        p[0..2].copy_from_slice(&kind.to_le_bytes());
        p[2..4].copy_from_slice(&2u16.to_le_bytes());
        p[4..6].copy_from_slice(&(((16 + body) / 8) as u16).to_le_bytes());
        p[8..16].copy_from_slice(&trans_id.to_le_bytes());
        p[16..16 + payload.len()].copy_from_slice(payload);
        p[16 + body..].copy_from_slice(&((w as u64) << 32).to_le_bytes());
        self.ring_write(&pages, w, &p);
        self.w32(ctl, ((w + need) % size) as u32);
        true
    }

    /// Write raw bytes (e.g. a bad descriptor) at the host-to-guest write position and move
    /// the write index by `advance` bytes.
    pub fn host_send_raw(&mut self, relid: u32, bytes: &[u8], advance: usize) {
        let pages = self.opens[&relid].in_pages.clone();
        let ctl = pages[0] * PAGE as u64;
        let size = (pages.len() - 1) * PAGE;
        let w = self.r32(ctl) as usize;
        self.ring_write(&pages, w, bytes);
        self.w32(ctl, ((w + advance) % size) as u32);
    }

    /// Overwrite the write index of the host-to-guest ring of `relid`.
    pub fn corrupt_inbound_write_index(&mut self, relid: u32, value: u32) {
        let ctl = self.opens[&relid].in_pages[0] * PAGE as u64;
        self.w32(ctl, value);
    }
    /// Control words (write, read) of the host-to-guest ring.
    pub fn inbound_indices(&self, relid: u32) -> (u32, u32) {
        let ctl = self.opens[&relid].in_pages[0] * PAGE as u64;
        (self.r32(ctl), self.r32(ctl + 4))
    }
    /// All bytes of both rings of `relid`, to prove a rejected ring was not written.
    pub fn snapshot(&self, relid: u32) -> Vec<u8> {
        let o = &self.opens[&relid];
        let mut v = Vec::new();
        for p in o.out_pages.iter().chain(&o.in_pages) {
            let mut b = vec![0u8; PAGE];
            self.read(p * PAGE as u64, &mut b);
            v.extend(b);
        }
        v
    }
    pub fn is_open(&self, relid: u32) -> bool {
        self.opens.contains_key(&relid)
    }
    pub fn gpadl_count(&self) -> usize {
        self.gpadls.len()
    }
    pub fn version(&self) -> Option<u32> {
        self.connected
    }

    /// Echo service: consume guest packets on the channel with connection id `conn`.
    fn on_signal(&mut self, conn: u32) -> u64 {
        let Some((&relid, _)) = self.opens.iter().find(|(_, o)| o.conn == conn) else {
            return INVALID_PARAMETER;
        };
        let pages = self.opens[&relid].out_pages.clone();
        let ctl = pages[0] * PAGE as u64;
        let size = (pages.len() - 1) * PAGE;
        loop {
            let (w, r) = (self.r32(ctl) as usize, self.r32(ctl + 4) as usize);
            if w == r {
                break;
            }
            if w % 8 != 0 || w >= size {
                self.violations.push(format!("guest write index {w}"));
                break;
            }
            let mut d = [0u8; 16];
            self.ring_read(&pages, r, &mut d);
            let (off, len) = (rd16(&d, 2) as usize * 8, rd16(&d, 4) as usize * 8);
            let mut t = [0u8; 8];
            self.ring_read(&pages, r + len, &mut t);
            let kind = rd16(&d, 0);
            let head_ok = match kind {
                6 => off == 16,
                9 => off >= 40 && off <= len,
                _ => false,
            };
            if !head_ok || len < 16 || (rd64(&t, 0) >> 32) as usize != r {
                self.violations.push(format!("guest packet at {r}"));
                self.w32(ctl + 4, ((r + len + 8) % size) as u32);
                continue;
            }
            let mut payload = vec![0u8; len - off];
            self.ring_read(&pages, r + off, &mut payload);
            if kind == 9 {
                // reserved u32, range count u32, byte count u32, byte offset u32, pfns.
                let mut h = vec![0u8; off - 16];
                self.ring_read(&pages, r + 16, &mut h);
                let ranges = rd32(&h, 4);
                let (count, offset) = (rd32(&h, 8), rd32(&h, 12));
                let pfns: Vec<u64> = (0..(h.len() - 16) / 8)
                    .map(|i| rd64(&h, 16 + 8 * i))
                    .collect();
                let spans = (offset as usize + count as usize).div_ceil(PAGE);
                if ranges != 1 || offset as usize >= PAGE || count == 0 || pfns.len() != spans {
                    self.violations.push(format!(
                        "gpa_direct at {r}: ranges {ranges} offset {offset} count {count} pfns {}",
                        pfns.len()
                    ));
                }
                self.gpa.push(GpaPacket {
                    trans_id: rd64(&d, 8),
                    flags: rd16(&d, 6),
                    byte_offset: offset,
                    byte_count: count,
                    pfns,
                    payload: payload.clone(),
                });
            }
            self.w32(ctl + 4, ((r + len + 8) % size) as u32);
            if self.knobs.echo {
                let tid = rd64(&d, 8);
                if self.host_send(relid, 11, tid, &payload) {
                    self.echoed += 1;
                }
            }
        }
        OK
    }

    fn hypercall(&mut self, x: [u64; 8]) -> [u64; 8] {
        let control = x[1];
        let code = control & 0xffff;
        let fast = control & (1 << 16) != 0;
        self.hypercalls.push(code);
        let mut out = [0u64; 8];
        if self.regs.get(&0x0009_0002).copied().unwrap_or(0) == 0 && code != 0x51 {
            self.violations
                .push(format!("hypercall {code:#x} before guest os id"));
            out[0] = ACCESS_DENIED;
            return out;
        }
        out[0] = match (code, fast) {
            (0x50, true) | (0x51, true) => {
                if x[2] != u64::MAX || x[3] != 0xffff_fffe || (control >> 32) & 0xfff != 1 {
                    INVALID_INPUT
                } else {
                    let reg = x[4] as u32;
                    if code == 0x50 {
                        out[6] = *self.regs.get(&reg).unwrap_or(&if (0x000a_0000..0x000a_0010)
                            .contains(&reg)
                        {
                            1 << 16
                        } else {
                            0
                        });
                        OK
                    } else if reg == 0x0009_0002
                        && self.regs.get(&reg).copied().unwrap_or(0) == 0
                        && x[6] == 0
                    {
                        INVALID_PARAMETER
                    } else {
                        self.reg_writes.push((reg, x[6]));
                        if reg == 0x000a_0014 {
                            self.eoms += 1;
                        } else {
                            self.regs.insert(reg, x[6]);
                        }
                        OK
                    }
                }
            }
            (0x5c, false) => {
                if self.knobs.busy_posts > 0 {
                    self.knobs.busy_posts -= 1;
                    INSUFFICIENT_BUFFERS
                } else {
                    let mut hdr = [0u8; 16];
                    if x[2] % 8 != 0 || !self.read(x[2], &mut hdr) {
                        INVALID_PARAMETER
                    } else {
                        let (conn, kind, size) =
                            (rd32(&hdr, 0), rd32(&hdr, 8), rd32(&hdr, 12) as usize);
                        if kind != 1 || size == 0 || size > 240 {
                            INVALID_PARAMETER
                        } else {
                            let mut b = vec![0u8; size];
                            self.read(x[2] + 16, &mut b);
                            self.chmsg(conn, &b)
                        }
                    }
                }
            }
            (0x5d, true) => self.on_signal(x[2] as u32),
            _ => INVALID_CODE,
        };
        out
    }
}

impl Platform for Model {
    fn hvc(&mut self, x: [u64; 8]) -> [u64; 8] {
        let r = if x[0] == 0x8600_ff01 {
            let u = self.knobs.uid;
            [
                u[0] as u64,
                u[1] as u64,
                u[2] as u64,
                u[3] as u64,
                0,
                0,
                0,
                0,
            ]
        } else if x[0] == 0x4600_0001 {
            self.hypercall(x)
        } else {
            [u64::MAX, 0, 0, 0, 0, 0, 0, 0]
        };
        self.deliver();
        r
    }
    fn alloc(&mut self, pages: usize) -> Option<Region> {
        let len = pages * PAGE;
        let ptr = unsafe { alloc_zeroed(Layout::from_size_align(len, PAGE).unwrap()) };
        assert!(!ptr.is_null());
        let gpa = self.next_gpa;
        // Leave a guard page between blocks so out-of-range GPAs are caught.
        self.next_gpa += (len + PAGE) as u64;
        self.blocks.push(Block { gpa, ptr, len });
        // SAFETY: the block lives until the model drops, which outlives the driver using it.
        Some(unsafe { Region::new(gpa, ptr, len) })
    }
    fn relax(&mut self) {
        self.deliver();
    }
}
