//! The storvsc driver: VSTOR initialisation, SCSI request blocks over GPA-direct packets,
//! and the `BlockDevice` view of one LUN.
//!
//! One request is in flight at a time. Its data goes through the caller's `Dma` bounce
//! buffer, which is poisoned before every read and copied out only after the completion
//! with the matching request id reports success and the full transfer length.

use crate::proto::*;
use crate::scsi;
use crate::{
    get_u32, put_u16, put_u32, BlockDevice, Dma, Error, Transport, HV_PAGE, PKT_COMP,
    PKT_DATA_INBAND, POLL_LIMIT,
};

/// Largest bounce buffer used (and so the longest PFN list sent).
pub const MAX_BOUNCE_PAGES: usize = 32;
/// Receive buffer for one inbound packet.
const RX_LEN: usize = 256;
/// Byte written over the bounce buffer before every read.
pub const POISON: u8 = 0xa5;
/// TEST UNIT READY attempts while the device reports unit attention or not ready.
const TUR_TRIES: u32 = 4;

/// SCSI address of the disk on the controller. Azure puts the OS disk at 0:0:0.
/// CONFIRM on Azure (ENUMERATE_BUS is counted, not parsed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub path: u8,
    pub target: u8,
    pub lun: u8,
}

impl Address {
    pub const OS_DISK: Address = Address {
        path: 0,
        target: 0,
        lun: 0,
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub requests: u32,
    pub completions: u32,
    /// Completions whose request id was not the one in flight (dropped).
    pub stray_completions: u32,
    /// In-band packets from the host that are not completions (ENUMERATE_BUS and others).
    pub unsolicited: u32,
    pub unit_attentions: u32,
    pub last_reject: Option<Error>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    None,
    Read,
    Write,
}

pub struct Storvsc<T: Transport, D: Dma> {
    pub t: T,
    dma: D,
    addr: Address,
    next_id: u64,
    pub version: u16,
    pub max_transfer: u32,
    pub max_channels: u16,
    block_size: u32,
    blocks: u64,
    removed: bool,
    pub stats: Stats,
}

impl<T: Transport, D: Dma> Storvsc<T, D> {
    /// Initialise the VSTOR channel and the disk at `addr`.
    pub fn init(t: T, dma: D, addr: Address) -> Result<Self, Error> {
        if dma.gpa() % HV_PAGE as u64 != 0
            || dma.len() == 0
            || dma.len() % HV_PAGE != 0
            || dma.len() / HV_PAGE > MAX_BOUNCE_PAGES
        {
            return Err(Error::BadDevice("bounce buffer"));
        }
        let mut s = Storvsc {
            t,
            dma,
            addr,
            next_id: 1,
            version: 0,
            max_transfer: 0,
            max_channels: 0,
            block_size: 0,
            blocks: 0,
            removed: false,
            stats: Stats::default(),
        };
        s.control_ok(OP_BEGIN_INITIALIZATION, |_| {})?;
        for v in VERSIONS {
            let (c, _) = s.control(OP_QUERY_PROTOCOL_VERSION, |p| {
                crate::put_u16(p, V_MAJOR_MINOR, v);
                crate::put_u16(p, V_REVISION, 0);
            })?;
            if get_u32(&c, P_STATUS) == 0 {
                s.version = v;
                break;
            }
        }
        if s.version == 0 {
            return Err(Error::VersionRejected);
        }
        let (c, n) = s.control_ok(OP_QUERY_PROPERTIES, |_| {})?;
        if n < PROP_LEN {
            return Err(Error::BadCompletion("properties too short"));
        }
        s.max_channels = crate::get_u16(&c, PROP_MAX_CHANNELS);
        s.max_transfer = get_u32(&c, PROP_MAX_TRANSFER);
        s.control_ok(OP_END_INITIALIZATION, |_| {})?;
        s.unit_ready()?;
        s.capacity()?;
        let chunk = s.chunk();
        if s.block_size == 0 || chunk < s.block_size {
            return Err(Error::BadDevice("max transfer below one block"));
        }
        Ok(s)
    }

    pub fn address(&self) -> Address {
        self.addr
    }

    /// Bytes per request: the host's limit, the bounce size, whole blocks.
    fn chunk(&self) -> u32 {
        let c = self.max_transfer.min(self.dma.len() as u32);
        match self.block_size {
            0 => c,
            b => c / b * b,
        }
    }

    fn reject(&mut self, e: Error) {
        self.stats.last_reject = Some(e);
    }

    /// Wait for the completion of request `id`. Strays are dropped and counted.
    fn wait(&mut self, id: u64, buf: &mut [u8; RX_LEN]) -> Result<usize, Error> {
        for _ in 0..POLL_LIMIT {
            if self.removed {
                return Err(Error::Removed);
            }
            let p = match self.t.recv(buf)? {
                None => {
                    self.t.relax();
                    continue;
                }
                Some(p) => p,
            };
            if p.kind == PKT_COMP {
                if p.trans_id != id && !cfg!(feature = "no-id-check") {
                    self.stats.stray_completions += 1;
                    self.reject(Error::BadRequestId {
                        want: id,
                        got: p.trans_id,
                    });
                    continue;
                }
                self.stats.completions += 1;
                if p.len < P_UNION {
                    let e = Error::BadCompletion("shorter than header");
                    self.reject(e);
                    return Err(e);
                }
                if get_u32(buf, P_OP) != OP_COMPLETE_IO {
                    let e = Error::BadCompletion("not COMPLETE_IO");
                    self.reject(e);
                    return Err(e);
                }
                return Ok(p.len);
            }
            self.stats.unsolicited += 1;
            if p.kind == PKT_DATA_INBAND && p.len >= 4 && get_u32(buf, P_OP) == OP_REMOVE_DEVICE {
                self.removed = true;
                return Err(Error::Removed);
            }
        }
        Err(Error::Timeout("storvsc completion"))
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.stats.requests += 1;
        id
    }

    /// Control request over an in-band packet; returns the completion and its length.
    fn control(
        &mut self,
        op: u32,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<([u8; RX_LEN], usize), Error> {
        let mut p = [0u8; PKT_LEN];
        put_u32(&mut p, P_OP, op);
        put_u32(&mut p, P_FLAGS, FLAG_REQUEST_COMPLETION);
        fill(&mut p);
        let id = self.take_id();
        self.t.send_inband(id, &p)?;
        let mut c = [0u8; RX_LEN];
        let n = self.wait(id, &mut c)?;
        Ok((c, n))
    }

    fn control_ok(
        &mut self,
        op: u32,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<([u8; RX_LEN], usize), Error> {
        let (c, n) = self.control(op, fill)?;
        match get_u32(&c, P_STATUS) {
            0 => Ok((c, n)),
            status => Err(Error::VstorStatus { op, status }),
        }
    }

    /// Execute one SRB moving `len` bytes through the bounce buffer at offset 0.
    fn srb(&mut self, cdb: ([u8; 16], u8), dir: Dir, len: u32) -> Result<(), Error> {
        if self.removed {
            return Err(Error::Removed);
        }
        if len as usize > self.dma.len() {
            return Err(Error::Range);
        }
        let mut p = [0u8; PKT_LEN];
        put_u32(&mut p, P_OP, OP_EXECUTE_SRB);
        put_u32(&mut p, P_FLAGS, FLAG_REQUEST_COMPLETION);
        put_u16(&mut p, S_LENGTH, SRB_LEN);
        p[S_PATH] = self.addr.path;
        p[S_TARGET] = self.addr.target;
        p[S_LUN] = self.addr.lun;
        p[S_CDB_LEN] = cdb.1;
        p[S_SENSE_LEN] = SENSE_MAX;
        let (data_in, flags) = match dir {
            Dir::None => (DATA_NONE, 0),
            Dir::Read => (DATA_READ, SRB_FLAGS_DATA_IN),
            Dir::Write => (DATA_WRITE, SRB_FLAGS_DATA_OUT),
        };
        p[S_DATA_IN] = data_in;
        put_u32(&mut p, S_TRANSFER_LEN, len);
        p[S_CDB..S_CDB + CDB_MAX].copy_from_slice(&cdb.0);
        p[S_QUEUE_TAG] = QUEUE_TAG_UNTAGGED;
        p[S_QUEUE_ACTION] = QUEUE_ACTION_SIMPLE;
        put_u32(
            &mut p,
            S_SRB_FLAGS,
            SRB_FLAGS_DISABLE_SYNCH_TRANSFER | flags,
        );
        put_u32(&mut p, S_TIMEOUT, SRB_TIMEOUT_S);
        let id = self.take_id();
        if len == 0 {
            self.t.send_inband(id, &p)?;
        } else {
            let pages = (len as usize).div_ceil(HV_PAGE);
            let mut pfns = [0u64; MAX_BOUNCE_PAGES];
            let base = self.dma.gpa() / HV_PAGE as u64;
            for (i, f) in pfns[..pages].iter_mut().enumerate() {
                *f = base + i as u64;
            }
            self.t.send_gpa_direct(id, 0, len, &pfns[..pages], &p)?;
        }
        let mut c = [0u8; RX_LEN];
        let n = self.wait(id, &mut c)?;
        if n < S_CDB {
            let e = Error::BadCompletion("SRB completion too short");
            self.reject(e);
            return Err(e);
        }
        let status = get_u32(&c, P_STATUS);
        if status != 0 {
            return Err(Error::VstorStatus {
                op: OP_EXECUTE_SRB,
                status,
            });
        }
        let srb = c[S_SRB_STATUS];
        let st = c[S_SCSI_STATUS];
        if srb & SRB_STATUS_MASK != SRB_STATUS_SUCCESS || st != scsi::GOOD {
            let (mut key, mut asc, mut ascq) = (0xff, 0, 0);
            if srb & SRB_STATUS_AUTOSENSE_VALID != 0 && st == scsi::CHECK_CONDITION {
                let sl = (c[S_SENSE_LEN].min(SENSE_MAX) as usize).min(n.saturating_sub(S_CDB));
                if let Some(k) = scsi::sense(&c[S_CDB..S_CDB + sl]) {
                    (key, asc, ascq) = k;
                }
            }
            return Err(Error::Scsi {
                srb,
                scsi: st,
                sense_key: key,
                asc,
                ascq,
            });
        }
        let got = get_u32(&c, S_TRANSFER_LEN);
        if got != len && !cfg!(feature = "no-length-check") {
            let e = Error::ShortTransfer { want: len, got };
            self.reject(e);
            return Err(e);
        }
        Ok(())
    }

    fn unit_ready(&mut self) -> Result<(), Error> {
        let mut last = Error::Timeout("unit ready");
        for _ in 0..TUR_TRIES {
            match self.srb(scsi::test_unit_ready(), Dir::None, 0) {
                Ok(()) => return Ok(()),
                Err(
                    e @ Error::Scsi {
                        sense_key: scsi::KEY_UNIT_ATTENTION | scsi::KEY_NOT_READY,
                        ..
                    },
                ) => {
                    self.stats.unit_attentions += 1;
                    last = e;
                }
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    fn capacity(&mut self) -> Result<(), Error> {
        self.dma.fill(0, 32, POISON);
        self.srb(scsi::read_capacity_10(), Dir::Read, 8)?;
        let mut d = [0u8; 8];
        self.dma.read(0, &mut d);
        let (last, bs) = scsi::parse_capacity_10(&d);
        let (last, bs) = if last == u32::MAX {
            self.dma.fill(0, 32, POISON);
            self.srb(scsi::read_capacity_16(32), Dir::Read, 32)?;
            let mut d = [0u8; 32];
            self.dma.read(0, &mut d);
            scsi::parse_capacity_16(&d)
        } else {
            (last as u64, bs)
        };
        if !(bs == 512 || bs == 4096) {
            return Err(Error::BadDevice("block size"));
        }
        self.block_size = bs;
        self.blocks = last.checked_add(1).ok_or(Error::BadDevice("capacity"))?;
        Ok(())
    }

    /// Range check: whole blocks, inside the device, before anything is sent.
    fn check(&self, lba: u64, len: usize) -> Result<u64, Error> {
        let bs = self.block_size as usize;
        if len == 0 || len % bs != 0 {
            return Err(Error::Range);
        }
        let n = (len / bs) as u64;
        match lba.checked_add(n) {
            Some(end) if end <= self.blocks => Ok(n),
            _ => Err(Error::Range),
        }
    }

    /// UNMAP / discard: not implemented in this ticket.
    pub fn discard(&mut self, _lba: u64, _blocks: u64) -> Result<(), Error> {
        Err(Error::Unsupported("storvsc_unmap"))
    }

    /// Sub-channels (multi-queue): not implemented in this ticket.
    pub fn open_subchannels(&mut self) -> Result<(), Error> {
        Err(Error::Unsupported("storvsc_subchannels"))
    }
}

impl<T: Transport, D: Dma> BlockDevice for Storvsc<T, D> {
    fn block_size(&self) -> u32 {
        self.block_size
    }
    fn blocks(&self) -> u64 {
        self.blocks
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.check(lba, buf.len())?;
        let bs = self.block_size as usize;
        let chunk = self.chunk() as usize;
        let mut done = 0;
        while done < buf.len() {
            let n = chunk.min(buf.len() - done);
            let at = lba + (done / bs) as u64;
            self.dma.fill(0, n, POISON);
            self.srb(scsi::rw_16(false, at, (n / bs) as u32), Dir::Read, n as u32)?;
            self.dma.read(0, &mut buf[done..done + n]);
            done += n;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), Error> {
        self.check(lba, buf.len())?;
        let bs = self.block_size as usize;
        let chunk = self.chunk() as usize;
        let mut done = 0;
        while done < buf.len() {
            let n = chunk.min(buf.len() - done);
            let at = lba + (done / bs) as u64;
            self.dma.write(0, &buf[done..done + n]);
            self.srb(scsi::rw_16(true, at, (n / bs) as u32), Dir::Write, n as u32)?;
            done += n;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.srb(scsi::synchronize_cache_10(), Dir::None, 0)
    }
}
