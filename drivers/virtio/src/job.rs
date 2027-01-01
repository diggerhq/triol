//! Guest side of the host-mediated job I/O protocol.
//!
//! The host attaches three virtio-blk devices and never mounts a host directory:
//! a read-only **base** volume, a read-only staged **input** volume whose `job` entry is the
//! script, and a fresh, writable, per-run **scratch** volume whose header carries the run
//! nonce. The guest appends records to scratch from sector 1:
//!
//! | Bytes | Field |
//! |---|---|
//! | 0..4 | `TREC` |
//! | 4..8 | sequence number, le32, from 0 |
//! | 8..12 | kind, le32: 1 file, 2 log line, 3 end, 4 full |
//! | 12..16 | name length, le32 |
//! | 16..24 | data length, le64 |
//! | 24..40 | run nonce (from the scratch header) |
//! | 40..72 | SHA-256 of nonce, seq (le32), kind (le32), name, data |
//! | 72..96 | zero |
//!
//! Name and data follow, padded with zeros to a whole sector. One sector is always held back
//! for the terminator, so a job that runs out of space ends with a `full` record instead of a
//! torn one. `end` and `full` carry 8 bytes: le32 status (exit code, or bytes refused) and
//! le32 count of records before the terminator. Records are flushed before the terminator,
//! and the terminator is flushed before the guest reports success.

use crate::blk::Error as IoErr;
use crate::sha256::Sha256;
use crate::volume::{self, Entry, Kind, VolError, Volume};
use crate::{BlockIo, Diag, SECTOR};

pub const REC_MAGIC: &[u8; 4] = b"TREC";
pub const REC_HDR: usize = 96;
pub const K_FILE: u32 = 1;
pub const K_LOG: u32 = 2;
pub const K_END: u32 = 3;
pub const K_FULL: u32 = 4;
/// Largest script the guest will run.
pub const SCRIPT_MAX: usize = 4096;
/// Largest single record payload a job may emit (bounds `fill`).
pub const RECORD_MAX: u64 = 1 << 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobError {
    Io(IoErr),
    Vol(VolError),
    /// The scratch volume already holds records: it was not fresh.
    StaleScratch,
    /// A device has the wrong role (e.g. a writable base or a read-only scratch).
    Role(&'static str),
    /// Bad script line (1-based).
    Script(u32),
    /// Named file not present.
    Missing(u32),
    /// The scratch volume is full; a `full` terminator was written.
    Full,
    /// The script asked to stop without a terminator.
    Crash,
    /// A diagnostic probe observed the wrong device behaviour.
    Probe(&'static str),
}

impl From<IoErr> for JobError {
    fn from(e: IoErr) -> Self {
        JobError::Io(e)
    }
}
impl From<VolError> for JobError {
    fn from(e: VolError) -> Self {
        match e {
            VolError::Io(e) => JobError::Io(e),
            e => JobError::Vol(e),
        }
    }
}

/// Appends records to a scratch volume.
pub struct Writer {
    nonce: [u8; 16],
    next: u64,
    limit: u64,
    seq: u32,
    done: bool,
}

impl Writer {
    /// Check that `dev` holds a fresh scratch volume and start writing after its header.
    pub fn open<D: BlockIo>(dev: &mut D) -> Result<Self, JobError> {
        if dev.read_only() {
            return Err(JobError::Role("scratch read-only"));
        }
        let vol = volume::open(dev, false)?;
        if vol.kind != Kind::Scratch {
            return Err(JobError::Role("scratch kind"));
        }
        let mut s = [0u8; SECTOR];
        dev.read(1, &mut s)?;
        if s.iter().any(|&b| b != 0) {
            return Err(JobError::StaleScratch);
        }
        Ok(Self {
            nonce: vol.id,
            next: 1,
            limit: vol.sectors,
            seq: 0,
            done: false,
        })
    }

    pub fn next_sector(&self) -> u64 {
        self.next
    }
    pub fn records(&self) -> u32 {
        self.seq
    }

    fn header(&self, kind: u32, name: &[u8], len: u64, d: [u8; 32]) -> [u8; REC_HDR] {
        let mut h = [0u8; REC_HDR];
        h[0..4].copy_from_slice(REC_MAGIC);
        h[4..8].copy_from_slice(&self.seq.to_le_bytes());
        h[8..12].copy_from_slice(&kind.to_le_bytes());
        h[12..16].copy_from_slice(&(name.len() as u32).to_le_bytes());
        h[16..24].copy_from_slice(&len.to_le_bytes());
        h[24..40].copy_from_slice(&self.nonce);
        h[40..72].copy_from_slice(&d);
        h
    }

    /// Emit a record whose data is produced in order by `fill(pos, buf)`. `fill` is called
    /// twice over the whole range (digest pass, then write pass) and must be deterministic.
    pub fn emit<D, F>(
        &mut self,
        dev: &mut D,
        kind: u32,
        name: &[u8],
        len: u64,
        mut fill: F,
    ) -> Result<(), JobError>
    where
        D: BlockIo,
        F: FnMut(u64, &mut [u8]) -> Result<(), JobError>,
    {
        if self.done {
            return Err(JobError::Full);
        }
        if name.len() > volume::NAME_MAX || len > RECORD_MAX {
            return Err(JobError::Script(0));
        }
        let total = REC_HDR as u64 + name.len() as u64 + len;
        let need = total.div_ceil(SECTOR as u64);
        let terminal = kind == K_END || kind == K_FULL;
        // Data records must leave one sector for the terminator.
        let reserve = if terminal || cfg!(feature = "no-full-reserve") {
            0
        } else {
            1
        };
        let room = self.limit - self.next - reserve;
        if need > room {
            if cfg!(feature = "no-full-reserve") {
                return Err(JobError::Full);
            }
            let refused = u32::try_from(total).unwrap_or(u32::MAX);
            self.terminate(dev, K_FULL, refused)?;
            return Err(JobError::Full);
        }

        let mut s = Sha256::new();
        s.update(&self.nonce);
        s.update(&self.seq.to_le_bytes());
        s.update(&kind.to_le_bytes());
        s.update(name);
        let mut chunk = [0u8; 512];
        let mut pos = 0u64;
        while pos < len {
            let n = (len - pos).min(chunk.len() as u64) as usize;
            fill(pos, &mut chunk[..n])?;
            s.update(&chunk[..n]);
            pos += n as u64;
        }
        let hdr = self.header(kind, name, len, s.finish());

        // Stream header || name || data || zero padding, one sector at a time.
        let mut sec = [0u8; SECTOR];
        let mut at = 0usize; // fill level of `sec`
        let mut sector = self.next;
        let put = |bytes: &[u8],
                   sec: &mut [u8; SECTOR],
                   at: &mut usize,
                   sector: &mut u64,
                   dev: &mut D|
         -> Result<(), JobError> {
            let mut b = bytes;
            while !b.is_empty() {
                let n = (SECTOR - *at).min(b.len());
                sec[*at..*at + n].copy_from_slice(&b[..n]);
                *at += n;
                b = &b[n..];
                if *at == SECTOR {
                    dev.write(*sector, sec)?;
                    *sector += 1;
                    *at = 0;
                }
            }
            Ok(())
        };
        put(&hdr, &mut sec, &mut at, &mut sector, dev)?;
        put(name, &mut sec, &mut at, &mut sector, dev)?;
        let mut pos = 0u64;
        while pos < len {
            let n = (len - pos).min(chunk.len() as u64) as usize;
            fill(pos, &mut chunk[..n])?;
            put(&chunk[..n], &mut sec, &mut at, &mut sector, dev)?;
            pos += n as u64;
        }
        if at != 0 {
            sec[at..].fill(0);
            dev.write(sector, &sec)?;
            sector += 1;
        }
        debug_assert_eq!(sector, self.next + need);
        self.next = sector;
        self.seq += 1;
        Ok(())
    }

    fn terminate<D: BlockIo>(
        &mut self,
        dev: &mut D,
        kind: u32,
        status: u32,
    ) -> Result<(), JobError> {
        dev.flush()?;
        let mut data = [0u8; 8];
        data[0..4].copy_from_slice(&status.to_le_bytes());
        data[4..8].copy_from_slice(&self.seq.to_le_bytes());
        self.emit(dev, kind, b"", 8, |p, b| {
            b.copy_from_slice(&data[p as usize..p as usize + b.len()]);
            Ok(())
        })?;
        dev.flush()?;
        self.done = true;
        Ok(())
    }

    /// Write the `end` terminator with the job's exit status.
    pub fn finish<D: BlockIo>(&mut self, dev: &mut D, status: i32) -> Result<(), JobError> {
        self.terminate(dev, K_END, status as u32)
    }

    pub fn log<D: BlockIo>(&mut self, dev: &mut D, line: &[u8]) -> Result<(), JobError> {
        self.emit(dev, K_LOG, b"", line.len() as u64, |p, b| {
            b.copy_from_slice(&line[p as usize..p as usize + b.len()]);
            Ok(())
        })
    }
}

/// The three job devices after role checks.
pub struct Job<'a, B, I, S> {
    pub base: &'a mut B,
    pub input: &'a mut I,
    pub scratch: &'a mut S,
    pub base_vol: Volume,
    pub input_vol: Volume,
    pub out: Writer,
}

/// Outcome of a job that ran to a terminator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done {
    pub status: i32,
    pub records: u32,
    pub resets: u32,
}

fn hex(d: &[u8; 32], out: &mut [u8; 64]) {
    const H: &[u8; 16] = b"0123456789abcdef";
    for (i, b) in d.iter().enumerate() {
        out[2 * i] = H[(b >> 4) as usize];
        out[2 * i + 1] = H[(b & 15) as usize];
    }
}

fn parse_u64(s: &[u8]) -> Option<u64> {
    if s.is_empty() || s.len() > 12 {
        return None;
    }
    let mut v = 0u64;
    for &c in s {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (c - b'0') as u64;
    }
    Some(v)
}

/// Deterministic `fill` pattern; the host checker recomputes it.
pub fn pattern(pos: u64) -> u8 {
    (pos.wrapping_mul(31).wrapping_add(7) & 0xff) as u8
}

impl<'a, B: Diag, I: Diag, S: Diag> Job<'a, B, I, S> {
    /// Check roles and verify the base and input payload digests.
    pub fn open(base: &'a mut B, input: &'a mut I, scratch: &'a mut S) -> Result<Self, JobError> {
        if !base.read_only() {
            return Err(JobError::Role("base writable"));
        }
        if !input.read_only() {
            return Err(JobError::Role("input writable"));
        }
        let base_vol = volume::open(base, true)?;
        if base_vol.kind != Kind::Base {
            return Err(JobError::Role("base kind"));
        }
        let input_vol = volume::open(input, true)?;
        if input_vol.kind != Kind::Input {
            return Err(JobError::Role("input kind"));
        }
        let out = Writer::open(scratch)?;
        Ok(Self {
            base,
            input,
            scratch,
            base_vol,
            input_vol,
            out,
        })
    }

    fn lookup(&mut self, spec: &[u8], line: u32) -> Result<(bool, Entry), JobError> {
        let (is_base, name) = if let Some(n) = spec.strip_prefix(b"base:") {
            (true, n)
        } else if let Some(n) = spec.strip_prefix(b"in:") {
            (false, n)
        } else {
            return Err(JobError::Script(line));
        };
        let e = if is_base {
            volume::find(self.base, &self.base_vol, name)?
        } else {
            volume::find(self.input, &self.input_vol, name)?
        };
        e.map(|e| (is_base, e)).ok_or(JobError::Missing(line))
    }

    fn read_src(
        &mut self,
        is_base: bool,
        e: &Entry,
        pos: u64,
        buf: &mut [u8],
    ) -> Result<(), JobError> {
        if is_base {
            volume::read_at(self.base, e, pos, buf)?;
        } else {
            volume::read_at(self.input, e, pos, buf)?;
        }
        Ok(())
    }

    /// Run the `job` script from the input volume. `trace` sees each script line before it runs.
    pub fn run(&mut self, mut trace: impl FnMut(&[u8])) -> Result<Done, JobError> {
        let e = volume::find(self.input, &self.input_vol, b"job")?.ok_or(JobError::Missing(0))?;
        if e.len as usize > SCRIPT_MAX {
            return Err(JobError::Script(0));
        }
        let mut script = [0u8; SCRIPT_MAX];
        let script = &mut script[..e.len as usize];
        volume::read_at(self.input, &e, 0, script)?;
        let mut resets = 0u32;
        let mut status = 0i32;
        for (i, raw) in script.split(|&c| c == b'\n').enumerate() {
            let line = (i + 1) as u32;
            if raw.is_empty() || raw[0] == b'#' {
                continue;
            }
            trace(raw);
            let mut w = raw.splitn(3, |&c| c == b' ');
            let op = w.next().unwrap_or(b"");
            let a = w.next();
            let b = w.next();
            match (op, a, b) {
                (b"log", Some(_), _) => {
                    let text = &raw[4..];
                    let sc = &mut *self.scratch;
                    self.out.log(sc, text)?;
                }
                (b"hash", Some(src), None) => {
                    let (is_base, e) = self.lookup(src, line)?;
                    let mut s = Sha256::new();
                    let mut buf = [0u8; SECTOR];
                    let mut pos = 0;
                    while pos < e.len {
                        let n = (e.len - pos).min(SECTOR as u64) as usize;
                        self.read_src(is_base, &e, pos, &mut buf[..n])?;
                        s.update(&buf[..n]);
                        pos += n as u64;
                    }
                    let mut h = [0u8; 64];
                    hex(&s.finish(), &mut h);
                    let mut msg = [0u8; 160];
                    let parts: [&[u8]; 4] = [b"sha256 ", src, b" ", &h];
                    let mut n = 0;
                    for p in parts {
                        msg[n..n + p.len()].copy_from_slice(p);
                        n += p.len();
                    }
                    let sc = &mut *self.scratch;
                    self.out.log(sc, &msg[..n])?;
                }
                (b"copy" | b"upper", Some(src), Some(dst)) => {
                    if !volume::valid_name(dst) {
                        return Err(JobError::Script(line));
                    }
                    let upper = op == b"upper";
                    let (is_base, e) = self.lookup(src, line)?;
                    let (base, input) = (&mut *self.base, &mut *self.input);
                    let sc = &mut *self.scratch;
                    self.out.emit(sc, K_FILE, dst, e.len, |pos, buf| {
                        if is_base {
                            volume::read_at(base, &e, pos, buf)?;
                        } else {
                            volume::read_at(input, &e, pos, buf)?;
                        }
                        if upper {
                            buf.make_ascii_uppercase();
                        }
                        Ok(())
                    })?;
                }
                (b"fill", Some(n), Some(dst)) => {
                    let n = parse_u64(n).ok_or(JobError::Script(line))?;
                    if !volume::valid_name(dst) || n > RECORD_MAX {
                        return Err(JobError::Script(line));
                    }
                    let sc = &mut *self.scratch;
                    self.out.emit(sc, K_FILE, dst, n, |pos, buf| {
                        for (i, b) in buf.iter_mut().enumerate() {
                            *b = pattern(pos + i as u64);
                        }
                        Ok(())
                    })?;
                }
                (b"reset", None, None) => {
                    // Reset the scratch device with a write of junk in flight at the next
                    // record's sector, recover, and carry on: the next record overwrites it.
                    let at = self.out.next_sector();
                    self.scratch.reset_during_write(at, &[0x52; SECTOR])?;
                    match self.scratch.write(at, &[0u8; SECTOR]) {
                        Err(IoErr::NeedsRecover) => {}
                        _ => return Err(JobError::Probe("io accepted after reset")),
                    }
                    self.scratch.recover()?;
                    resets += 1;
                    let sc = &mut *self.scratch;
                    self.out.log(sc, b"reset recovered")?;
                }
                (b"probe-short", None, None) => {
                    // A read that starts on the last sector and runs past the end: the driver
                    // refuses it, and so must the device; afterwards I/O still works.
                    let cap = self.input.sectors();
                    let mut buf = [0u8; 2 * SECTOR];
                    if self.input.read(cap - 1, &mut buf) != Err(IoErr::Range) {
                        return Err(JobError::Probe("driver range"));
                    }
                    let dev = self.input.read_unchecked(cap - 1, &mut buf);
                    if dev != Err(IoErr::IoError) {
                        return Err(JobError::Probe("device past end"));
                    }
                    self.input.read(cap - 1, &mut buf[..SECTOR])?;
                    volume::open(self.input, true)?;
                    let sc = &mut *self.scratch;
                    self.out
                        .log(sc, b"short read refused: driver range, device ioerr")?;
                }
                (b"probe-base-write", None, None) => {
                    let mut h = [0u8; SECTOR];
                    self.base.read(0, &mut h)?;
                    if self.base.write(0, &h) != Err(IoErr::ReadOnly) {
                        return Err(JobError::Probe("driver ro"));
                    }
                    h[100] ^= 0xff;
                    if self.base.write_unchecked(0, &h) != Err(IoErr::IoError) {
                        return Err(JobError::Probe("device ro"));
                    }
                    volume::open(self.base, true)?;
                    let sc = &mut *self.scratch;
                    self.out
                        .log(sc, b"base write refused: driver ro, device ioerr")?;
                }
                (b"crash", None, None) => return Err(JobError::Crash),
                (b"exit", Some(n), None) => {
                    status = parse_u64(n)
                        .filter(|&v| v < 256)
                        .ok_or(JobError::Script(line))? as i32;
                    break;
                }
                _ => return Err(JobError::Script(line)),
            }
        }
        let sc = &mut *self.scratch;
        self.out.finish(sc, status)?;
        Ok(Done {
            status,
            records: self.out.records() - 1,
            resets,
        })
    }
}
