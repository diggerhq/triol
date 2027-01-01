//! Host model of the Hyper-V storage VSP (storvsp) side of one VMBus channel, with a disk
//! held in memory. Written for the tests from the public VSTOR and SCSI layouts, with its
//! own constants: it does not use the driver's `proto` or `scsi` modules, so a layout
//! mistake in the driver shows up as a model rejection rather than agreeing with itself.
//!
//! It checks every request strictly (init order, packet sizes, SRB fields, the GPA range
//! against the CDB) and answers with completions on a queue the driver polls. Data for a
//! read lands in guest memory only when its completion is delivered, as on a real host.
//! Fault hooks inject the failures the negative controls need.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use tirol_storvsc::{Dma, Error, Received, Transport};

// VMBus packet types.
const INBAND: u16 = 6;
const GPA_DIRECT: u16 = 9;
const COMP: u16 = 11;

// VSTOR operations and layout (packet: op, flags, status, 52-byte union).
const COMPLETE_IO: u32 = 1;
const REMOVE_DEVICE: u32 = 2;
const EXECUTE_SRB: u32 = 3;
const BEGIN_INIT: u32 = 7;
const END_INIT: u32 = 8;
const QUERY_VERSION: u32 = 9;
const QUERY_PROPS: u32 = 10;
const ENUMERATE_BUS: u32 = 11;
const PACKET: usize = 64;
const U: usize = 12;
const STATUS_FAIL: u32 = 0xc000_0001;

pub const PAGE: usize = 4096;

/// Guest memory window shared by the test `Dma` and the model.
#[derive(Clone)]
pub struct Mem {
    pub gpa: u64,
    pub bytes: Rc<RefCell<Vec<u8>>>,
}

impl Mem {
    pub fn new(gpa: u64, pages: usize) -> Mem {
        Mem {
            gpa,
            bytes: Rc::new(RefCell::new(vec![0; pages * PAGE])),
        }
    }
}

impl Dma for Mem {
    fn gpa(&self) -> u64 {
        self.gpa
    }
    fn len(&self) -> usize {
        self.bytes.borrow().len()
    }
    fn read(&self, off: usize, out: &mut [u8]) {
        out.copy_from_slice(&self.bytes.borrow()[off..off + out.len()]);
    }
    fn write(&self, off: usize, src: &[u8]) {
        self.bytes.borrow_mut()[off..off + src.len()].copy_from_slice(src);
    }
    fn fill(&self, off: usize, len: usize, byte: u8) {
        self.bytes.borrow_mut()[off..off + len].fill(byte);
    }
}

#[derive(Default, Clone, Debug)]
pub struct Faults {
    /// Versions the host refuses.
    pub refuse_versions: Vec<u16>,
    /// Before the next data completion, deliver a completion with a different request id.
    pub stray_before_next_io: bool,
    /// Deliver only that stray; the real completion never comes.
    pub drop_real: bool,
    /// The next data request reports (and moves) only this many bytes, with SRB success.
    pub short_next_io: Option<u32>,
    /// The next data request fails with CHECK CONDITION, MEDIUM ERROR 11/00.
    pub medium_error_next_io: bool,
    /// Report UNIT ATTENTION to this many TEST UNIT READY commands first.
    pub unit_attentions: u32,
    /// Send an unsolicited ENUMERATE_BUS before the next completion.
    pub enumerate_before_next: bool,
    /// The next completion is cut to 8 bytes.
    pub truncate_next_completion: bool,
    /// Send REMOVE_DEVICE instead of the next data completion.
    pub remove_on_next_io: bool,
    /// Report this in QUERY_PROPERTIES.
    pub max_transfer: u32,
    /// Report a last LBA of 0xffffffff in READ CAPACITY(10).
    pub force_rc16: bool,
}

struct Out {
    kind: u16,
    id: u64,
    payload: Vec<u8>,
    /// Bytes to place in guest memory at (gpa, data) when this packet is delivered.
    dma: Option<(u64, Vec<u8>)>,
}

pub struct Host {
    pub disk: Vec<u8>,
    pub block: u32,
    pub mem: Mem,
    pub faults: Faults,
    pub log: Vec<String>,
    /// Model-side protocol violations seen (the driver sent something wrong).
    pub violations: Vec<String>,
    pub ios: u32,
    pub flushes: u32,
    pub max_request_bytes: u32,
    began: bool,
    version: Option<u16>,
    ended: bool,
    out: VecDeque<Out>,
}

impl Host {
    pub fn new(disk: Vec<u8>, block: u32, mem: Mem) -> Host {
        assert_eq!(disk.len() % block as usize, 0);
        Host {
            disk,
            block,
            mem,
            faults: Faults {
                max_transfer: 0x20000,
                ..Faults::default()
            },
            log: vec![],
            violations: vec![],
            ios: 0,
            flushes: 0,
            max_request_bytes: 0,
            began: false,
            version: None,
            ended: false,
            out: VecDeque::new(),
        }
    }

    fn violation(&mut self, s: String) {
        self.violations.push(s);
    }

    fn push(&mut self, kind: u16, id: u64, payload: Vec<u8>, dma: Option<(u64, Vec<u8>)>) {
        if self.faults.enumerate_before_next && kind == COMP {
            self.faults.enumerate_before_next = false;
            let mut e = vec![0u8; PACKET];
            e[0..4].copy_from_slice(&ENUMERATE_BUS.to_le_bytes());
            self.out.push_back(Out {
                kind: INBAND,
                id: 0,
                payload: e,
                dma: None,
            });
        }
        let mut payload = payload;
        if self.faults.truncate_next_completion && kind == COMP {
            self.faults.truncate_next_completion = false;
            payload.truncate(8);
        }
        self.out.push_back(Out {
            kind,
            id,
            payload,
            dma,
        });
    }

    fn complete(&mut self, id: u64, status: u32, srb: Option<&[u8]>) {
        let mut c = vec![0u8; PACKET];
        c[0..4].copy_from_slice(&COMPLETE_IO.to_le_bytes());
        c[8..12].copy_from_slice(&status.to_le_bytes());
        if let Some(s) = srb {
            c[U..U + s.len()].copy_from_slice(s);
        }
        self.push(COMP, id, c, None);
    }

    fn control(&mut self, id: u64, p: &[u8]) {
        if p.len() != PACKET {
            self.violation(format!("control packet length {}", p.len()));
        }
        let op = u32::from_le_bytes(p[0..4].try_into().unwrap());
        let flags = u32::from_le_bytes(p[4..8].try_into().unwrap());
        if flags != 1 {
            self.violation(format!("op {op} flags {flags:#x}"));
        }
        self.log.push(format!("op {op}"));
        match op {
            BEGIN_INIT => {
                self.began = true;
                self.complete(id, 0, None)
            }
            QUERY_VERSION => {
                let v = u16::from_le_bytes([p[U], p[U + 1]]);
                let ok = self.began
                    && self.version.is_none()
                    && matches!(v, 0x0501 | 0x0600 | 0x0602)
                    && !self.faults.refuse_versions.contains(&v);
                if ok {
                    self.version = Some(v);
                }
                self.complete(id, if ok { 0 } else { STATUS_FAIL }, None)
            }
            QUERY_PROPS => {
                let mut pr = [0u8; 24];
                pr[4..6].copy_from_slice(&1u16.to_le_bytes());
                pr[12..16].copy_from_slice(&self.faults.max_transfer.to_le_bytes());
                let st = if self.version.is_some() {
                    0
                } else {
                    STATUS_FAIL
                };
                self.complete(id, st, Some(&pr))
            }
            END_INIT => {
                let st = if self.version.is_some() {
                    self.ended = true;
                    0
                } else {
                    STATUS_FAIL
                };
                self.complete(id, st, None)
            }
            EXECUTE_SRB => self.srb(id, p, None),
            _ => {
                self.violation(format!("unknown op {op}"));
                self.complete(id, STATUS_FAIL, None)
            }
        }
    }

    /// One SRB; `range` is (gpa, byte_count) for GPA-direct packets.
    fn srb(&mut self, id: u64, p: &[u8], range: Option<(u64, u32)>) {
        if !self.ended {
            self.violation("SRB before END_INITIALIZATION".into());
            return self.complete(id, STATUS_FAIL, None);
        }
        let s = &p[U..U + 52];
        let length = u16::from_le_bytes([s[0], s[1]]);
        let cdb_len = s[8] as usize;
        let data_in = s[10];
        let xfer = u32::from_le_bytes(s[12..16].try_into().unwrap());
        let cdb: Vec<u8> = s[16..16 + cdb_len.min(16)].to_vec();
        let srb_flags = u32::from_le_bytes(s[40..44].try_into().unwrap());
        if length != 52 || s[9] != 20 || !(6..=16).contains(&cdb_len) {
            self.violation(format!(
                "srb header len {length} sense {} cdb {cdb_len}",
                s[9]
            ));
        }
        match (range, xfer) {
            (None, 0) => {}
            (Some((_, n)), x) if n == x && x > 0 => {}
            _ => self.violation(format!("transfer {xfer} vs range {range:?}")),
        }
        let want_dir = match cdb[0] {
            0x25 | 0x9e | 0x88 => 1,
            0x8a => 0,
            _ => 2,
        };
        if data_in != want_dir {
            self.violation(format!("cdb {:#x} data_in {data_in}", cdb[0]));
        }
        let dir_flag = match data_in {
            1 => 0x40,
            0 => 0x80,
            _ => 0,
        };
        if srb_flags & 0xc0 != dir_flag {
            self.violation(format!("srb flags {srb_flags:#x}"));
        }
        self.log.push(format!("scsi {:#04x} xfer {xfer}", cdb[0]));
        let mut resp = s.to_vec();
        let gpa = range.map(|r| r.0).unwrap_or(0);
        let good = |resp: &mut Vec<u8>, n: u32| {
            resp[2] = 0x01;
            resp[3] = 0;
            resp[12..16].copy_from_slice(&n.to_le_bytes());
            resp[16..36].fill(0);
        };
        let check = |resp: &mut Vec<u8>, key: u8, asc: u8, ascq: u8| {
            resp[2] = 0x04 | 0x80;
            resp[3] = 0x02;
            resp[9] = 18;
            resp[12..16].fill(0);
            resp[16..36].fill(0);
            resp[16] = 0x70;
            resp[18] = key;
            resp[23] = 10;
            resp[28] = asc;
            resp[29] = ascq;
        };
        let blocks = (self.disk.len() / self.block as usize) as u64;
        match cdb[0] {
            0x00 => {
                if self.faults.unit_attentions > 0 {
                    self.faults.unit_attentions -= 1;
                    check(&mut resp, 6, 0x29, 0);
                } else {
                    good(&mut resp, 0);
                }
                self.push(COMP, id, completion(&resp), None)
            }
            0x25 => {
                let last = if self.faults.force_rc16 {
                    u32::MAX
                } else {
                    (blocks - 1).min(u32::MAX as u64 - 1) as u32
                };
                let mut d = last.to_be_bytes().to_vec();
                d.extend_from_slice(&self.block.to_be_bytes());
                good(&mut resp, 8);
                self.push(COMP, id, completion(&resp), Some((gpa, d)))
            }
            0x9e if cdb[1] & 0x1f == 0x10 => {
                let mut d = vec![0u8; 32];
                d[0..8].copy_from_slice(&(blocks - 1).to_be_bytes());
                d[8..12].copy_from_slice(&self.block.to_be_bytes());
                good(&mut resp, 32);
                self.push(COMP, id, completion(&resp), Some((gpa, d)))
            }
            0x88 | 0x8a => self.rw(id, &cdb, xfer, gpa, resp, blocks),
            0x35 => {
                self.flushes += 1;
                good(&mut resp, 0);
                self.push(COMP, id, completion(&resp), None)
            }
            _ => {
                check(&mut resp, 5, 0x20, 0);
                self.push(COMP, id, completion(&resp), None)
            }
        }
    }

    fn rw(&mut self, id: u64, cdb: &[u8], xfer: u32, gpa: u64, mut resp: Vec<u8>, blocks: u64) {
        let write = cdb[0] == 0x8a;
        let lba = u64::from_be_bytes(cdb[2..10].try_into().unwrap());
        let n = u32::from_be_bytes(cdb[10..14].try_into().unwrap());
        let bytes = n as u64 * self.block as u64;
        self.ios += 1;
        self.max_request_bytes = self.max_request_bytes.max(xfer);
        if bytes != xfer as u64 {
            self.violation(format!("cdb blocks {n} vs transfer {xfer}"));
        }
        if xfer > self.faults.max_transfer {
            self.violation(format!(
                "transfer {xfer} over max {}",
                self.faults.max_transfer
            ));
        }
        let sense = |resp: &mut Vec<u8>, key: u8, asc: u8| {
            resp[2] = 0x04 | 0x80;
            resp[3] = 0x02;
            resp[9] = 18;
            resp[12..16].fill(0);
            resp[16..36].fill(0);
            resp[16] = 0x70;
            resp[18] = key;
            resp[23] = 10;
            resp[28] = asc;
        };
        if lba.checked_add(n as u64).is_none_or(|e| e > blocks) {
            self.violation(format!("lba {lba}+{n} past {blocks}"));
            sense(&mut resp, 5, 0x21);
            return self.push(COMP, id, completion(&resp), None);
        }
        if self.faults.remove_on_next_io {
            self.faults.remove_on_next_io = false;
            let mut r = vec![0u8; PACKET];
            r[0..4].copy_from_slice(&REMOVE_DEVICE.to_le_bytes());
            return self.push(INBAND, 0, r, None);
        }
        if self.faults.medium_error_next_io {
            self.faults.medium_error_next_io = false;
            sense(&mut resp, 3, 0x11);
            return self.push(COMP, id, completion(&resp), None);
        }
        let mut moved = xfer;
        if let Some(s) = self.faults.short_next_io.take() {
            moved = s.min(xfer);
        }
        let off = (lba * self.block as u64) as usize;
        let dma = if write {
            let mut d = vec![0u8; moved as usize];
            self.mem_read(gpa, &mut d);
            self.disk[off..off + moved as usize].copy_from_slice(&d);
            None
        } else {
            Some((gpa, self.disk[off..off + moved as usize].to_vec()))
        };
        resp[2] = 0x01;
        resp[3] = 0;
        resp[12..16].copy_from_slice(&moved.to_le_bytes());
        resp[16..36].fill(0);
        let c = completion(&resp);
        if self.faults.stray_before_next_io {
            self.faults.stray_before_next_io = false;
            // A well-formed success completion for a request that is not in flight.
            self.push(COMP, id.wrapping_add(0x1000), c.clone(), None);
            if self.faults.drop_real {
                return;
            }
        }
        self.push(COMP, id, c, dma);
    }

    fn mem_read(&self, gpa: u64, out: &mut [u8]) {
        let off = (gpa - self.mem.gpa) as usize;
        out.copy_from_slice(&self.mem.bytes.borrow()[off..off + out.len()]);
    }
}

fn completion(srb: &[u8]) -> Vec<u8> {
    let mut c = vec![0u8; PACKET];
    c[0..4].copy_from_slice(&COMPLETE_IO.to_le_bytes());
    c[U..U + srb.len()].copy_from_slice(srb);
    c
}

impl Transport for Host {
    fn send_inband(&mut self, trans_id: u64, payload: &[u8]) -> Result<(), Error> {
        self.control(trans_id, payload);
        Ok(())
    }

    fn send_gpa_direct(
        &mut self,
        trans_id: u64,
        byte_offset: u32,
        byte_count: u32,
        pfns: &[u64],
        payload: &[u8],
    ) -> Result<(), Error> {
        // The range must be inside the shared window and the PFNs contiguous (the model
        // only knows one window), and cover exactly offset + count.
        let pages = (byte_offset as usize + byte_count as usize).div_ceil(PAGE);
        let base = self.mem.gpa / PAGE as u64;
        let len = self.mem.bytes.borrow().len();
        let contiguous = pfns.windows(2).all(|w| w[1] == w[0] + 1);
        let inside = pfns
            .first()
            .is_some_and(|&f| f >= base && (f - base) as usize * PAGE + pages * PAGE <= len);
        if pfns.len() != pages || !contiguous || !inside || byte_offset as usize >= PAGE {
            self.violation(format!(
                "gpa range off {byte_offset} count {byte_count} pfns {pfns:x?}"
            ));
            self.complete(trans_id, STATUS_FAIL, None);
            return Ok(());
        }
        let gpa = pfns[0] * PAGE as u64 + byte_offset as u64;
        let op = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        if op != EXECUTE_SRB || payload.len() != PACKET {
            self.violation(format!("gpa-direct op {op} len {}", payload.len()));
            self.complete(trans_id, STATUS_FAIL, None);
            return Ok(());
        }
        self.srb(trans_id, payload, Some((gpa, byte_count)));
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8]) -> Result<Option<Received>, Error> {
        let Some(o) = self.out.pop_front() else {
            return Ok(None);
        };
        if o.payload.len() > buf.len() {
            return Err(Error::Transport("buffer too small"));
        }
        if let Some((gpa, d)) = o.dma {
            let off = (gpa - self.mem.gpa) as usize;
            self.mem.bytes.borrow_mut()[off..off + d.len()].copy_from_slice(&d);
        }
        buf[..o.payload.len()].copy_from_slice(&o.payload);
        Ok(Some(Received {
            kind: o.kind,
            trans_id: o.id,
            len: o.payload.len(),
        }))
    }
}
