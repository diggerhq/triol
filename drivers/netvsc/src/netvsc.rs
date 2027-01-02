//! The netvsc driver: NetVSP handshake, receive and send buffers, RNDIS bring-up, and the
//! frame path in both directions.
//!
//! Receive: the host writes RNDIS messages into the guest's receive buffer and sends a type 7
//! (transfer-page) packet naming the ranges. Every range is checked against the buffer and
//! the section the host announced, every RNDIS message by `rndis::parse`; a bad range or
//! message is dropped and counted (`Stats`), the others in the same packet still count, and
//! the packet is always completed so the host gets its buffer space back. One bad packet
//! never stops the receive path.
//!
//! Send: each RNDIS message goes into a free send-buffer section, then a NetVSP
//! SEND_RNDIS_PKT names it. The section is busy until the host completes that packet; a
//! completion for a section that is not busy, or for an unknown transaction, is counted as
//! stray and changes nothing.

use crate::nvsp::{self, Msg, RecvSection};
use crate::rndis::{self, Drop, Host};
use crate::{
    get_u32, Error, Region, Transport, MAX_FRAME, MIN_FRAME, PKT_COMP, PKT_DATA_INBAND,
    PKT_DATA_XFER_PAGES, POLL_LIMIT,
};

/// Receive queue depth (frames taken from the host, not yet read by the stack).
pub const RXQ: usize = 16;
/// Largest VMBus packet the driver takes: header (ranges) plus in-band NetVSP message.
pub const PKT_BUF: usize = 4096;
/// Most send sections tracked; a larger send buffer leaves the rest unused.
pub const MAX_SECTIONS: usize = 256;

const TID_NVSP: u64 = 0x4e56_5350_0000_0000;
const TID_SEND: u64 = 0x5345_4e44_0000_0000;
const TID_MASK: u64 = 0xffff_ffff_0000_0000;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Receive buffer size in 4 KiB pages.
    pub recv_pages: usize,
    /// Send buffer size in 4 KiB pages.
    pub send_pages: usize,
    pub mtu: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            recv_pages: 512,
            send_pages: 256,
            mtu: 1500,
        }
    }
}

/// Counters a run reports. Dropped input changes nothing but these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub rx_frames: u32,
    pub tx_frames: u32,
    /// RNDIS messages (or single ranges) dropped.
    pub rndis_dropped: u32,
    pub last_drop: Option<Drop>,
    /// Whole transfer-page packets dropped (bad header, page set or NetVSP message).
    pub xfer_dropped: u32,
    pub last_xfer_error: Option<&'static str>,
    /// Completions sent for host transfer-page packets.
    pub rx_completions: u32,
    pub stray_completions: u32,
    pub tx_errors: u32,
    /// Host NetVSP messages this ticket does not handle (counted, not parsed further).
    pub nvsp_ignored: u32,
    pub rxq_overflow: u32,
    pub link_changes: u32,
    /// Control completions whose request id is not the one awaited.
    pub stale_control: u32,
}

pub struct Netvsc<T: Transport> {
    pub t: T,
    pub nvsp_version: u32,
    pub ndis_version: (u32, u32),
    pub mac: [u8; 6],
    pub link_up: bool,
    pub stats: Stats,
    recv: Region,
    recv_section: RecvSection,
    send: Region,
    section_size: usize,
    sections: usize,
    busy: [u64; MAX_SECTIONS / 64],
    next_tid: u64,
    next_req: u32,
    reply: Option<(u64, Msg)>,
    control: [u8; rndis::MAX_CONTROL],
    control_len: Option<usize>,
    rxq: [[u8; MAX_FRAME]; RXQ],
    rxlen: [usize; RXQ],
    rxhead: usize,
    rxn: usize,
    pkt: [u8; PKT_BUF],
}

impl<T: Transport> Netvsc<T> {
    /// NetVSP init (newest version the host takes), NDIS config and version, receive and send
    /// buffers, then RNDIS initialize, permanent MAC and packet filter.
    pub fn open(t: T, cfg: Config) -> Result<Self, Error> {
        if cfg.recv_pages == 0 || cfg.send_pages == 0 || cfg.mtu as usize + 14 > MAX_FRAME {
            return Err(Error::BadArgument("config"));
        }
        let mut t = t;
        // Allocated first; described to the host after version negotiation.
        let recv = t.alloc(cfg.recv_pages).ok_or(Error::NoMemory)?;
        let send = t.alloc(cfg.send_pages).ok_or(Error::NoMemory)?;
        let mut nv = Netvsc {
            t,
            nvsp_version: 0,
            ndis_version: (0, 0),
            mac: [0; 6],
            link_up: false,
            stats: Stats::default(),
            recv,
            recv_section: RecvSection {
                offset: 0,
                sub_alloc_size: 0,
                num_sub_allocs: 0,
                end_offset: 0,
            },
            send,
            section_size: 0,
            sections: 0,
            busy: [0; MAX_SECTIONS / 64],
            next_tid: 1,
            next_req: 1,
            reply: None,
            control: [0; rndis::MAX_CONTROL],
            control_len: None,
            rxq: [[0; MAX_FRAME]; RXQ],
            rxlen: [0; RXQ],
            rxhead: 0,
            rxn: 0,
            pkt: [0; PKT_BUF],
        };
        nv.negotiate()?;
        if nv.nvsp_version != nvsp::VERSION_1 {
            let m = nvsp::ndis_config(cfg.mtu + 14, nvsp::CAP_IEEE8021Q);
            nv.t.send_inband(0, &m, false)?;
        }
        nv.ndis_version = if nv.nvsp_version > 0x0004_0000 {
            (6, 30)
        } else {
            (6, 1)
        };
        let m = nvsp::ndis_version(nv.ndis_version.0, nv.ndis_version.1);
        nv.t.send_inband(0, &m, false)?;
        nv.setup_recv()?;
        nv.setup_send()?;
        nv.rndis_init()?;
        nv.link_up = true;
        Ok(nv)
    }

    fn negotiate(&mut self) -> Result<(), Error> {
        for v in nvsp::VERSIONS {
            match self.request(&nvsp::init(v))? {
                Msg::InitComplete { status, .. } if status == nvsp::STATUS_SUCCESS => {
                    self.nvsp_version = v;
                    return Ok(());
                }
                Msg::InitComplete { .. } => {}
                _ => return Err(Error::BadMessage("nvsp init reply")),
            }
        }
        Err(Error::VersionRejected)
    }

    fn setup_recv(&mut self) -> Result<(), Error> {
        let r = self.recv;
        let g = self.t.create_gpadl(&r)?;
        let Msg::RecvBufComplete { status, section } = self.request(&nvsp::send_recv_buf(g))?
        else {
            return Err(Error::BadMessage("nvsp recv buf reply"));
        };
        if status != nvsp::STATUS_SUCCESS {
            return Err(Error::NvspStatus {
                msg: nvsp::SEND_RECV_BUF,
                status,
            });
        }
        let s = section.ok_or(Error::BadMessage("nvsp recv sections"))?;
        if s.offset > s.end_offset || s.end_offset as usize > r.len() || s.sub_alloc_size == 0 {
            return Err(Error::BadMessage("nvsp recv section"));
        }
        self.recv_section = s;
        Ok(())
    }

    fn setup_send(&mut self) -> Result<(), Error> {
        let r = self.send;
        let g = self.t.create_gpadl(&r)?;
        let Msg::SendBufComplete {
            status,
            section_size,
        } = self.request(&nvsp::send_send_buf(g))?
        else {
            return Err(Error::BadMessage("nvsp send buf reply"));
        };
        if status != nvsp::STATUS_SUCCESS {
            return Err(Error::NvspStatus {
                msg: nvsp::SEND_SEND_BUF,
                status,
            });
        }
        let size = section_size as usize;
        if size < rndis::PACKET_HEADER_LEN + MAX_FRAME || size > r.len() {
            return Err(Error::BadMessage("nvsp send section size"));
        }
        self.section_size = size;
        self.sections = (r.len() / size).min(MAX_SECTIONS);
        Ok(())
    }

    fn rndis_init(&mut self) -> Result<(), Error> {
        let mut b = [0u8; rndis::INIT_LEN];
        let req = self.req();
        let n = rndis::initialize(req, (self.section_size) as u32, &mut b);
        let c = self.control_request(req, &b[..n], rndis::INITIALIZE_CMPLT)?;
        if c.len() < rndis::INIT_CMPLT_LEN || get_u32(&c, 16) != 1 {
            return Err(Error::BadMessage("rndis init version"));
        }
        let mut b = [0u8; rndis::QUERY_LEN];
        let req = self.req();
        let n = rndis::query(req, rndis::OID_802_3_PERMANENT_ADDRESS, &mut b);
        let c = self.control_request(req, &b[..n], rndis::QUERY_CMPLT)?;
        let info = rndis::query_info(&c).ok_or(Error::BadMessage("rndis query info"))?;
        if info.len() != 6 {
            return Err(Error::BadMessage("rndis mac length"));
        }
        self.mac.copy_from_slice(info);
        let mut b = [0u8; rndis::QUERY_LEN + 4];
        let req = self.req();
        let filter = rndis::FILTER_DIRECTED | rndis::FILTER_BROADCAST | rndis::FILTER_MULTICAST;
        let n = rndis::set_u32(req, rndis::OID_GEN_CURRENT_PACKET_FILTER, filter, &mut b);
        self.control_request(req, &b[..n], rndis::SET_CMPLT)?;
        Ok(())
    }

    fn req(&mut self) -> u32 {
        let r = self.next_req;
        self.next_req = self.next_req.wrapping_add(1).max(1);
        r
    }

    /// Send a NetVSP request with completion requested and wait for its completion.
    fn request(&mut self, m: &[u8]) -> Result<Msg, Error> {
        let tid = TID_NVSP | (self.next_tid & !TID_MASK);
        self.next_tid += 1;
        self.reply = None;
        self.t.send_inband(tid, m, true)?;
        for _ in 0..POLL_LIMIT {
            if let Some((id, msg)) = self.reply {
                if id == tid {
                    self.reply = None;
                    return Ok(msg);
                }
            }
            if !self.poll()? {
                self.t.relax();
            }
        }
        Err(Error::Timeout("nvsp"))
    }

    /// Send an RNDIS control message and wait for the completion of type `want` carrying
    /// request id `req`. Returns the completion bytes.
    fn control_request(
        &mut self,
        req: u32,
        m: &[u8],
        want: u32,
    ) -> Result<[u8; rndis::MAX_CONTROL], Error> {
        self.control_len = None;
        self.send_rndis(nvsp::CHANNEL_CONTROL, &[], m)?;
        for _ in 0..POLL_LIMIT {
            if let Some(len) = self.control_len.take() {
                let c = &self.control[..len];
                if get_u32(c, 0) == want && get_u32(c, 8) == req {
                    let status = get_u32(c, 12);
                    if status != rndis::STATUS_SUCCESS {
                        return Err(Error::RndisStatus { msg: want, status });
                    }
                    let mut out = [0u8; rndis::MAX_CONTROL];
                    out[..len].copy_from_slice(c);
                    return Ok(out);
                }
                self.stats.stale_control += 1;
            }
            if !self.poll()? {
                self.t.relax();
            }
        }
        Err(Error::Timeout("rndis control"))
    }

    fn free_section(&self) -> Option<usize> {
        (0..self.sections).find(|&i| self.busy[i / 64] & (1 << (i % 64)) == 0)
    }

    /// Copy `head` then `body` into a free send section and send it as one RNDIS message.
    fn send_rndis(&mut self, channel: u32, head: &[u8], body: &[u8]) -> Result<(), Error> {
        let len = head.len() + body.len();
        if len > self.section_size {
            return Err(Error::BadArgument("rndis message too large"));
        }
        let mut sec = self.free_section();
        let mut spins = 0;
        while sec.is_none() {
            if spins == POLL_LIMIT {
                return Err(Error::Timeout("send section"));
            }
            spins += 1;
            if !self.poll()? {
                self.t.relax();
            }
            sec = self.free_section();
        }
        let sec = sec.unwrap_or(0);
        let base = sec * self.section_size;
        self.send.write_bytes(base, head);
        self.send.write_bytes(base + head.len(), body);
        self.busy[sec / 64] |= 1 << (sec % 64);
        let m = nvsp::rndis_pkt(channel, sec as u32, len as u32);
        if let Err(e) = self.t.send_inband(TID_SEND | sec as u64, &m, true) {
            self.busy[sec / 64] &= !(1 << (sec % 64));
            return Err(e);
        }
        Ok(())
    }

    /// Send one Ethernet frame (no FCS).
    pub fn send_frame(&mut self, frame: &[u8]) -> Result<(), Error> {
        if !(MIN_FRAME..=MAX_FRAME).contains(&frame.len()) {
            return Err(Error::BadArgument("frame length"));
        }
        if !self.link_up {
            return Err(Error::LinkDown);
        }
        let mut h = [0u8; rndis::PACKET_HEADER_LEN];
        rndis::packet_header(frame.len(), &mut h);
        self.send_rndis(nvsp::CHANNEL_DATA, &h, frame)?;
        self.stats.tx_frames += 1;
        Ok(())
    }

    /// Take one received frame into `buf` (at least `MAX_FRAME` bytes), polling the channel
    /// once if none is queued. `Ok(None)` when nothing has arrived.
    pub fn recv_frame(&mut self, buf: &mut [u8]) -> Result<Option<usize>, Error> {
        if self.rxn == 0 {
            self.poll()?;
        }
        if self.rxn == 0 {
            return Ok(None);
        }
        let len = self.rxlen[self.rxhead];
        if buf.len() < len {
            return Err(Error::BadArgument("frame buffer"));
        }
        buf[..len].copy_from_slice(&self.rxq[self.rxhead][..len]);
        self.rxhead = (self.rxhead + 1) % RXQ;
        self.rxn -= 1;
        Ok(Some(len))
    }

    /// Frames queued and not yet read.
    pub fn queued(&self) -> usize {
        self.rxn
    }

    /// Send sections waiting for the host's completion.
    pub fn sends_in_flight(&self) -> u32 {
        self.busy.iter().map(|w| w.count_ones()).sum()
    }

    /// Handle one packet from the channel. Returns whether there was one.
    pub fn poll(&mut self) -> Result<bool, Error> {
        let Some(p) = self.t.recv(&mut self.pkt)? else {
            return Ok(false);
        };
        let (hl, len) = (p.head_len, p.len);
        if hl.checked_add(len).is_none_or(|e| e > PKT_BUF) {
            return Err(Error::Transport("transport length"));
        }
        match p.kind {
            PKT_COMP => self.completion(p.trans_id, hl, len),
            PKT_DATA_XFER_PAGES => self.xfer(p.trans_id, hl, len)?,
            PKT_DATA_INBAND => match nvsp::parse(&self.pkt[hl..hl + len]) {
                Ok(Msg::Unsupported(_)) => self.stats.nvsp_ignored += 1,
                _ => {
                    self.stats.nvsp_ignored += 1;
                    self.stats.last_xfer_error = Some("unexpected inband");
                }
            },
            _ => {
                self.stats.nvsp_ignored += 1;
                self.stats.last_xfer_error = Some("unexpected packet type");
            }
        }
        Ok(true)
    }

    fn completion(&mut self, tid: u64, hl: usize, len: usize) {
        let msg = nvsp::parse(&self.pkt[hl..hl + len]);
        if tid & TID_MASK == TID_SEND {
            let sec = (tid & 0xffff_ffff) as usize;
            let bit = 1u64 << (sec % 64);
            let busy = sec < self.sections && self.busy[sec / 64] & bit != 0;
            if !busy || !matches!(msg, Ok(Msg::RndisPktComplete { .. })) {
                self.stats.stray_completions += 1;
                return;
            }
            self.busy[sec / 64] &= !bit;
            if !matches!(msg, Ok(Msg::RndisPktComplete { status })
                if status == nvsp::STATUS_SUCCESS)
            {
                self.stats.tx_errors += 1;
            }
            return;
        }
        match msg {
            Ok(m) if tid & TID_MASK == TID_NVSP => self.reply = Some((tid, m)),
            _ => self.stats.stray_completions += 1,
        }
    }

    fn xfer_drop(&mut self, why: &'static str) {
        self.stats.xfer_dropped += 1;
        self.stats.last_xfer_error = Some(why);
    }

    fn range_drop(&mut self, d: Drop) {
        self.stats.rndis_dropped += 1;
        self.stats.last_drop = Some(d);
    }

    fn xfer(&mut self, tid: u64, hl: usize, len: usize) -> Result<(), Error> {
        let count = match nvsp::Xfer::parse(&self.pkt[..hl]) {
            Err(Error::BadMessage(w)) => {
                self.xfer_drop(w);
                0
            }
            Err(_) => 0,
            Ok(x) if x.pageset != nvsp::RECV_BUF_ID => {
                self.xfer_drop("xfer pageset");
                0
            }
            Ok(x) => match nvsp::parse(&self.pkt[hl..hl + len]) {
                Ok(Msg::RndisPkt { .. }) => x.count,
                _ => {
                    self.xfer_drop("xfer nvsp message");
                    0
                }
            },
        };
        for i in 0..count {
            // Re-parse (cheap, already checked) so no borrow of `pkt` is held across calls.
            let (off, n) = match nvsp::Xfer::parse(&self.pkt[..hl]) {
                Ok(x) => x.range(i),
                Err(_) => break,
            };
            self.range(off as usize, n as usize)?;
        }
        // Always return the buffer space, whatever was in it.
        self.t
            .send_completion(tid, &nvsp::rndis_pkt_complete(nvsp::STATUS_SUCCESS))?;
        self.stats.rx_completions += 1;
        Ok(())
    }

    fn range(&mut self, off: usize, n: usize) -> Result<(), Error> {
        let s = self.recv_section;
        let inside = off >= s.offset as usize
            && off
                .checked_add(n)
                .is_some_and(|e| e <= s.end_offset as usize && e <= self.recv.len());
        if !inside {
            self.range_drop(Drop::OutsideBuffer);
            return Ok(());
        }
        match rndis::parse(&self.recv, off, n) {
            Err(d) => self.range_drop(d),
            Ok(Host::Packet { off, len }) => {
                if self.rxn == RXQ {
                    self.stats.rxq_overflow += 1;
                    return Ok(());
                }
                let slot = (self.rxhead + self.rxn) % RXQ;
                // With `no-rndis-check` `len` is untrusted; the copy below is where it shows.
                self.recv.read_bytes(off, &mut self.rxq[slot][..len]);
                self.rxlen[slot] = len;
                self.rxn += 1;
                self.stats.rx_frames += 1;
            }
            Ok(Host::Completion { off, len, .. }) => {
                if len > rndis::MAX_CONTROL {
                    self.range_drop(Drop::BadLength);
                    return Ok(());
                }
                self.recv.read_bytes(off, &mut self.control[..len]);
                if self.control_len.replace(len).is_some() {
                    self.stats.stale_control += 1;
                }
            }
            Ok(Host::Status { status }) => {
                let up = match status {
                    rndis::STATUS_MEDIA_CONNECT => true,
                    rndis::STATUS_MEDIA_DISCONNECT => false,
                    _ => return Ok(()),
                };
                if up != self.link_up {
                    self.link_up = up;
                    self.stats.link_changes += 1;
                }
            }
            Ok(Host::Keepalive { req }) => {
                let mut b = [0u8; rndis::SET_CMPLT_LEN];
                crate::put_u32(&mut b, 0, rndis::KEEPALIVE_CMPLT);
                crate::put_u32(&mut b, 4, rndis::SET_CMPLT_LEN as u32);
                crate::put_u32(&mut b, 8, req);
                self.send_rndis(nvsp::CHANNEL_CONTROL, &[], &b)?;
            }
        }
        Ok(())
    }

    /// Entry points this ticket does not implement. Each returns `Unsupported`; the harness
    /// prints `T0 UNSUPPORTED netvsc <code>`.
    pub fn open_subchannels(&mut self, _n: u32) -> Result<(), Error> {
        Err(Error::Unsupported("netvsc_subchannels"))
    }
    pub fn set_offloads(&mut self, _csum: bool, _lso: bool) -> Result<(), Error> {
        Err(Error::Unsupported("netvsc_offloads"))
    }
    pub fn set_mtu(&mut self, _mtu: u32) -> Result<(), Error> {
        Err(Error::Unsupported("netvsc_set_mtu"))
    }
    /// RNDIS halt, buffer revoke and GPADL teardown.
    pub fn close(self) -> Result<(), Error> {
        Err(Error::Unsupported("netvsc_close"))
    }

    /// Bytes of receive buffer the host may use (for reports).
    pub fn recv_buffer_len(&self) -> usize {
        self.recv.len()
    }
    pub fn send_sections(&self) -> usize {
        self.sections
    }
    pub fn recv_sub_allocs(&self) -> u32 {
        self.recv_section.num_sub_allocs
    }
}

impl<T: Transport> crate::stack::Link for Netvsc<T> {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn send_frame(&mut self, f: &[u8]) -> Result<(), Error> {
        Netvsc::send_frame(self, f)
    }
    fn recv_frame(&mut self, buf: &mut [u8]) -> Result<Option<usize>, Error> {
        Netvsc::recv_frame(self, buf)
    }
    fn relax(&mut self) {
        self.t.relax()
    }
}
