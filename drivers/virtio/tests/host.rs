//! Host tests: the driver against a fake virtio-mmio block device with fault injection, and
//! the volume and job layers against memory disks.
use std::cell::RefCell;
use std::rc::Rc;
use tirol_virtio::blk::{Blk, DmaArea, Error, F_FLUSH, F_RO, F_VERSION_1, MAX_IO};
use tirol_virtio::job::{self, Job, JobError, Writer};
use tirol_virtio::mmio::*;
use tirol_virtio::sha256::digest;
use tirol_virtio::volume::{self, Kind, VolError};
use tirol_virtio::{BlockIo, Diag, SECTOR};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fault {
    None,
    Legacy,
    NoV1,
    RejectFeatures,
    SmallQueue,
    /// Complete with one byte less than the chain needs.
    Short,
    /// Never complete.
    Hang,
    /// Set DEVICE_NEEDS_RESET instead of completing.
    NeedsReset,
    /// Complete without writing the status byte.
    NoStatus,
    /// Complete with a descriptor id that was never posted.
    WrongId,
    /// Answer IOERR.
    IoErr,
}

struct Dev {
    disk: Vec<u8>,
    features: u64,
    status: u32,
    dsel: u32,
    drv: [u32; 2],
    drvsel: u32,
    qnum: u32,
    ready: u32,
    desc: u64,
    avail: u64,
    used: u64,
    last_avail: u16,
    used_idx: u16,
    fault: Fault,
    /// Faults apply to the Nth request from now (0 = next), once.
    fault_at: u32,
    notifies: u32,
    requests_done: u32,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Dev>>);

impl Fake {
    fn new(sectors: usize, ro: bool) -> Self {
        let mut features = F_VERSION_1 | F_FLUSH | (1 << 2) | (1 << 35); // SEG_MAX, RING_RESET: must not be accepted
        if ro {
            features |= F_RO;
        }
        Fake(Rc::new(RefCell::new(Dev {
            disk: vec![0; sectors * SECTOR],
            features,
            status: 0,
            dsel: 0,
            drv: [0; 2],
            drvsel: 0,
            qnum: 0,
            ready: 0,
            desc: 0,
            avail: 0,
            used: 0,
            last_avail: 0,
            used_idx: 0,
            fault: Fault::None,
            fault_at: 0,
            notifies: 0,
            requests_done: 0,
        })))
    }
    fn fault(&self, f: Fault) {
        let mut d = self.0.borrow_mut();
        d.fault = f;
        d.fault_at = 0;
    }
    fn with_disk(self, data: &[u8]) -> Self {
        self.0.borrow_mut().disk[..data.len()].copy_from_slice(data);
        self
    }
}

unsafe fn rd<T: Copy>(a: u64) -> T {
    std::ptr::read_volatile(a as *const T)
}
unsafe fn wr<T>(a: u64, v: T) {
    std::ptr::write_volatile(a as *mut T, v)
}

impl Dev {
    fn process(&mut self) {
        if self.ready == 0 || self.status & S_DRIVER_OK == 0 {
            return;
        }
        let qs = self.qnum as u64;
        // SAFETY: the driver gave host addresses of its DmaArea (pa == va in these tests).
        unsafe {
            let avail_idx: u16 = rd(self.avail + 2);
            while self.last_avail != avail_idx {
                let head: u16 = rd(self.avail + 4 + 2 * (self.last_avail as u64 % qs));
                self.last_avail = self.last_avail.wrapping_add(1);
                let mut chain = vec![];
                let mut i = head;
                loop {
                    let d = self.desc + 16 * i as u64;
                    let (addr, len, flags, next): (u64, u32, u16, u16) =
                        (rd(d), rd(d + 8), rd(d + 12), rd(d + 14));
                    chain.push((addr, len, flags));
                    if flags & 1 == 0 {
                        break;
                    }
                    i = next;
                }
                let (h, _, _) = chain[0];
                let (kind, sector): (u32, u64) = (rd(h), rd(h + 8));
                let (st_addr, _, _) = *chain.last().unwrap();
                let mut written = 1u32;
                let mut status = 0u8;
                let fault = if self.fault_at == 0 {
                    self.fault
                } else {
                    Fault::None
                };
                if self.fault_at > 0 {
                    self.fault_at -= 1;
                }
                match fault {
                    Fault::Hang => return,
                    Fault::NeedsReset => {
                        self.status |= S_NEEDS_RESET;
                        return;
                    }
                    _ => {}
                }
                if fault == Fault::IoErr {
                    status = 1;
                } else if chain.len() == 3 {
                    let (a, len, _) = chain[1];
                    let off = sector as usize * SECTOR;
                    if off + len as usize > self.disk.len() {
                        status = 1;
                    } else if kind == 0 {
                        for k in 0..len as usize {
                            wr(a + k as u64, self.disk[off + k]);
                        }
                        written += len;
                    } else if kind == 1 {
                        if self.features & F_RO != 0 {
                            status = 1;
                        } else {
                            for k in 0..len as usize {
                                self.disk[off + k] = rd(a + k as u64);
                            }
                        }
                    } else {
                        status = 2;
                    }
                } else if kind != 4 {
                    status = 2;
                }
                if fault != Fault::NoStatus {
                    wr(st_addr, status);
                }
                if fault == Fault::Short {
                    written -= 1;
                }
                let id = if fault == Fault::WrongId {
                    3u32
                } else {
                    head as u32
                };
                let slot = self.used + 4 + 8 * (self.used_idx as u64 % qs);
                wr(slot, id);
                wr(slot + 4, written);
                std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
                self.used_idx = self.used_idx.wrapping_add(1);
                wr(self.used + 2, self.used_idx);
                self.requests_done += 1;
                if fault != Fault::None {
                    self.fault = Fault::None;
                }
            }
        }
    }
}

impl Regs for Fake {
    fn read(&mut self, off: usize) -> u32 {
        let d = self.0.borrow();
        match off {
            MAGIC => MAGIC_VALUE,
            VERSION => {
                if d.fault == Fault::Legacy {
                    1
                } else {
                    2
                }
            }
            DEVICE_ID => DEVICE_BLOCK,
            DEVICE_FEATURES => {
                let f = if d.fault == Fault::NoV1 {
                    d.features & !F_VERSION_1
                } else {
                    d.features
                };
                if d.dsel == 0 {
                    f as u32
                } else if d.dsel == 1 {
                    (f >> 32) as u32
                } else {
                    0
                }
            }
            QUEUE_NUM_MAX => {
                if d.fault == Fault::SmallQueue {
                    2
                } else {
                    256
                }
            }
            QUEUE_READY => d.ready,
            STATUS => d.status,
            INTERRUPT_STATUS => 0,
            CONFIG_GENERATION => 0,
            CONFIG => (d.disk.len() / SECTOR) as u32,
            o if o == CONFIG + 4 => ((d.disk.len() / SECTOR) as u64 >> 32) as u32,
            _ => 0,
        }
    }
    fn write(&mut self, off: usize, v: u32) {
        let mut d = self.0.borrow_mut();
        match off {
            DEVICE_FEATURES_SEL => d.dsel = v,
            DRIVER_FEATURES_SEL => d.drvsel = v,
            DRIVER_FEATURES => {
                let s = d.drvsel as usize;
                if s < 2 {
                    d.drv[s] = v;
                }
            }
            QUEUE_NUM => d.qnum = v,
            QUEUE_READY => d.ready = v,
            QUEUE_DESC_LOW => d.desc = (d.desc & !0xffff_ffff) | v as u64,
            QUEUE_DESC_HIGH => d.desc = (d.desc & 0xffff_ffff) | (v as u64) << 32,
            QUEUE_DRIVER_LOW => d.avail = (d.avail & !0xffff_ffff) | v as u64,
            QUEUE_DRIVER_HIGH => d.avail = (d.avail & 0xffff_ffff) | (v as u64) << 32,
            QUEUE_DEVICE_LOW => d.used = (d.used & !0xffff_ffff) | v as u64,
            QUEUE_DEVICE_HIGH => d.used = (d.used & 0xffff_ffff) | (v as u64) << 32,
            QUEUE_NOTIFY => {
                d.notifies += 1;
                d.process();
            }
            STATUS => {
                if v == 0 {
                    d.status = 0;
                    d.ready = 0;
                    d.last_avail = 0;
                    d.used_idx = 0;
                    d.drv = [0; 2];
                    if matches!(d.fault, Fault::NeedsReset | Fault::Hang) {
                        d.fault = Fault::None;
                    }
                    return;
                }
                let mut v = v;
                if v & S_FEATURES_OK != 0 && d.status & S_FEATURES_OK == 0 {
                    let acc = d.drv[0] as u64 | (d.drv[1] as u64) << 32;
                    if d.fault == Fault::RejectFeatures || acc & !d.features != 0 {
                        v &= !S_FEATURES_OK;
                    }
                }
                d.status = v;
            }
            _ => {}
        }
    }
}

fn area() -> *mut DmaArea {
    Box::into_raw(Box::new(DmaArea::new()))
}

fn blk(f: &Fake) -> Result<Blk<Fake>, Error> {
    let a = area();
    // SAFETY: a fresh, leaked, exclusively owned area; the fake device uses host addresses.
    let mut b = unsafe { Blk::init(f.clone(), a, a as u64) }?;
    b.poll_limit = 1000;
    Ok(b)
}

// ---------- driver ----------

#[test]
fn roundtrip_and_feature_subset() {
    let f = Fake::new(64, false);
    let mut b = blk(&f).unwrap();
    assert_eq!(b.capacity(), 64);
    assert_eq!(
        b.features(),
        F_VERSION_1 | F_FLUSH,
        "only implemented features accepted"
    );
    let data: Vec<u8> = (0..3 * MAX_IO).map(|i| (i * 7) as u8).collect();
    b.write(5, &data).unwrap();
    b.flush().unwrap();
    let mut back = vec![0u8; data.len()];
    b.read(5, &mut back).unwrap();
    assert_eq!(back, data);
    assert_eq!(
        &f.0.borrow().disk[5 * SECTOR..5 * SECTOR + data.len()],
        &data[..]
    );
}

#[test]
fn rejects_legacy_missing_v1_rejected_features_small_queue() {
    let f = Fake::new(8, false);
    f.fault(Fault::Legacy);
    assert_eq!(blk(&f).err(), Some(Error::Version(1)));
    f.fault(Fault::NoV1);
    assert_eq!(blk(&f).err(), Some(Error::NoVersion1));
    assert!(f.0.borrow().status & S_FAILED != 0);
    f.fault(Fault::RejectFeatures);
    assert_eq!(blk(&f).err(), Some(Error::FeaturesRejected));
    f.fault(Fault::SmallQueue);
    assert_eq!(blk(&f).err(), Some(Error::Queue(2)));
}

#[test]
fn range_checked_before_submission() {
    let f = Fake::new(8, false);
    let mut b = blk(&f).unwrap();
    let n = f.0.borrow().notifies;
    let mut buf = [0u8; 2 * SECTOR];
    assert_eq!(b.read(7, &mut buf), Err(Error::Range));
    assert_eq!(b.read(u64::MAX, &mut buf[..SECTOR]), Err(Error::Range));
    assert_eq!(b.read(0, &mut buf[..100]), Err(Error::Range));
    assert_eq!(f.0.borrow().notifies, n, "nothing posted");
    // The device refuses it too, and stays usable.
    assert_eq!(b.diag_read_unchecked(7, &mut buf), Err(Error::IoError));
    b.read(7, &mut buf[..SECTOR]).unwrap();
}

#[test]
fn read_only_enforced_by_driver_and_device() {
    let f = Fake::new(8, true).with_disk(&[9u8; SECTOR]);
    let mut b = blk(&f).unwrap();
    assert!(b.read_only());
    let n = f.0.borrow().notifies;
    assert_eq!(b.write(0, &[1u8; SECTOR]), Err(Error::ReadOnly));
    assert_eq!(b.flush(), Err(Error::ReadOnly));
    assert_eq!(f.0.borrow().notifies, n);
    assert_eq!(
        b.diag_write_unchecked(0, &[1u8; SECTOR]),
        Err(Error::IoError)
    );
    assert_eq!(&f.0.borrow().disk[..SECTOR], &[9u8; SECTOR][..]);
}

fn recover_case(fault: Fault, want: Error) {
    let f = Fake::new(16, false);
    let mut b = blk(&f).unwrap();
    b.write(3, &[0x33; SECTOR]).unwrap();
    f.fault(fault);
    let mut buf = [0u8; SECTOR];
    assert_eq!(b.read(3, &mut buf), Err(want), "{fault:?}");
    assert!(b.is_broken());
    assert_eq!(
        b.read(3, &mut buf),
        Err(Error::NeedsRecover),
        "{fault:?}: refuses until recovered"
    );
    assert_eq!(b.write(3, &buf), Err(Error::NeedsRecover));
    b.recover().unwrap();
    b.read(3, &mut buf).unwrap();
    assert_eq!(buf, [0x33; SECTOR], "{fault:?}");
    assert_eq!(b.stats.recoveries, 1);
}

#[test]
fn short_io_requires_recovery() {
    recover_case(
        Fault::Short,
        Error::ShortIo {
            got: SECTOR as u32,
            want: SECTOR as u32 + 1,
        },
    );
}

#[test]
fn timeout_requires_recovery() {
    recover_case(Fault::Hang, Error::Timeout);
}

#[test]
fn needs_reset_requires_recovery() {
    recover_case(Fault::NeedsReset, Error::NeedsReset);
}

#[test]
fn missing_status_and_wrong_id_are_protocol_errors() {
    recover_case(Fault::NoStatus, Error::Protocol);
    recover_case(Fault::WrongId, Error::Protocol);
}

#[test]
fn short_read_never_returns_stale_bytes() {
    let f = Fake::new(16, false);
    let mut b = blk(&f).unwrap();
    let mut buf = [0x77u8; SECTOR];
    f.fault(Fault::Short);
    assert!(b.read(1, &mut buf).is_err());
    assert_eq!(buf, [0x77; SECTOR], "caller buffer untouched on failure");
}

#[test]
fn ioerr_leaves_device_usable() {
    let f = Fake::new(16, false);
    let mut b = blk(&f).unwrap();
    f.fault(Fault::IoErr);
    assert_eq!(b.write(1, &[1; SECTOR]), Err(Error::IoError));
    assert!(!b.is_broken());
    b.write(1, &[2; SECTOR]).unwrap();
}

#[test]
fn reset_during_write_then_recover() {
    let f = Fake::new(16, false);
    let mut b = blk(&f).unwrap();
    f.fault(Fault::Hang); // the write is posted but the device has not completed it
    b.diag_reset_during_write(4, &[0x52; SECTOR]).unwrap();
    assert_eq!(f.0.borrow().status, 0, "device reset");
    assert_eq!(b.write(4, &[1; SECTOR]), Err(Error::NeedsRecover));
    f.fault(Fault::None);
    b.recover().unwrap();
    b.write(4, &[1; SECTOR]).unwrap();
    let mut buf = [0u8; SECTOR];
    b.read(4, &mut buf).unwrap();
    assert_eq!(buf, [1; SECTOR]);
    // Queue indices restarted: many more requests after recovery wrap the ring correctly.
    for i in 0..40u8 {
        b.write(5, &[i; SECTOR]).unwrap();
        b.read(5, &mut buf).unwrap();
        assert_eq!(buf[0], i);
    }
}

// ---------- sha256 ----------

#[test]
fn sha256_vectors() {
    let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(
        hex(digest(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(digest(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(digest(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    let a = vec![b'a'; 1_000_000];
    assert_eq!(
        hex(digest(&a)),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

// ---------- volumes and jobs on memory disks ----------

struct Mem {
    d: Vec<u8>,
    ro: bool,
    fail_writes_after: Option<u32>,
    broken: bool,
}

impl BlockIo for Mem {
    fn sectors(&self) -> u64 {
        (self.d.len() / SECTOR) as u64
    }
    fn read_only(&self) -> bool {
        self.ro
    }
    fn read(&mut self, s: u64, b: &mut [u8]) -> Result<(), Error> {
        let o = s as usize * SECTOR;
        if o + b.len() > self.d.len() {
            return Err(Error::Range);
        }
        b.copy_from_slice(&self.d[o..o + b.len()]);
        Ok(())
    }
    fn write(&mut self, s: u64, b: &[u8]) -> Result<(), Error> {
        if self.broken {
            return Err(Error::NeedsRecover);
        }
        if self.ro {
            return Err(Error::ReadOnly);
        }
        if let Some(n) = self.fail_writes_after.as_mut() {
            if *n == 0 {
                return Err(Error::IoError);
            }
            *n -= 1;
        }
        let o = s as usize * SECTOR;
        if o + b.len() > self.d.len() {
            return Err(Error::Range);
        }
        self.d[o..o + b.len()].copy_from_slice(b);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

impl Diag for Mem {
    fn reset_during_write(&mut self, s: u64, b: &[u8]) -> Result<(), Error> {
        self.write(s, b)?;
        self.broken = true;
        Ok(())
    }
    fn recover(&mut self) -> Result<(), Error> {
        self.broken = false;
        Ok(())
    }
    fn read_unchecked(&mut self, _: u64, _: &mut [u8]) -> Result<(), Error> {
        Err(Error::IoError)
    }
    fn write_unchecked(&mut self, _: u64, _: &[u8]) -> Result<(), Error> {
        Err(Error::IoError)
    }
}

/// Test-side TWV1 builder (the independent one is tools/twv.py).
fn build(kind: Kind, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files = files.to_vec();
    files.sort();
    let pad = |v: &mut Vec<u8>| v.resize(v.len().div_ceil(SECTOR) * SECTOR, 0);
    let mut table = vec![];
    let mut data = vec![];
    let tsec = (files.len() * 64).div_ceil(SECTOR);
    let mut off = (1 + tsec) * SECTOR;
    for (n, d) in &files {
        let mut e = n.as_bytes().to_vec();
        e.resize(40, 0);
        e.extend((off as u64).to_le_bytes());
        e.extend((d.len() as u64).to_le_bytes());
        e.extend([0u8; 8]);
        table.extend(e);
        let mut d = d.to_vec();
        pad(&mut d);
        off += d.len();
        data.extend(d);
    }
    pad(&mut table);
    let mut payload = table;
    payload.extend(data);
    let dg = digest(&payload);
    let mut h = vec![0u8; SECTOR];
    h[0..8].copy_from_slice(b"TIROLVOL");
    h[8..12].copy_from_slice(&1u32.to_le_bytes());
    h[12..16].copy_from_slice(&(kind as u32).to_le_bytes());
    h[16..32].copy_from_slice(&dg[..16]);
    h[32..40].copy_from_slice(&(1 + payload.len() as u64 / SECTOR as u64).to_le_bytes());
    h[40..44].copy_from_slice(&(files.len() as u32).to_le_bytes());
    h[48..80].copy_from_slice(&dg);
    let hd = digest(&h[..480]);
    h[480..].copy_from_slice(&hd);
    h.extend(payload);
    h
}

fn scratch(sectors: usize) -> Mem {
    let mut d = vec![0u8; sectors * SECTOR];
    d[..SECTOR].copy_from_slice(&volume::scratch_header(&[0xab; 16], sectors as u64));
    Mem {
        d,
        ro: false,
        fail_writes_after: None,
        broken: false,
    }
}

fn devs(script: &str) -> (Mem, Mem) {
    let base = Mem {
        d: build(Kind::Base, &[("words.txt", b"alpha\nbeta\n")]),
        ro: true,
        fail_writes_after: None,
        broken: false,
    };
    let input = Mem {
        d: build(
            Kind::Input,
            &[("job", script.as_bytes()), ("a.txt", b"hello")],
        ),
        ro: true,
        fail_writes_after: None,
        broken: false,
    };
    (base, input)
}

/// Minimal record walk: returns (kind, name, data) for every record up to the terminator.
fn records(s: &Mem) -> Vec<(u32, Vec<u8>, Vec<u8>)> {
    let mut out = vec![];
    let mut pos = SECTOR;
    loop {
        let h = &s.d[pos..pos + 96];
        assert_eq!(&h[..4], b"TREC");
        let kind = u32::from_le_bytes(h[8..12].try_into().unwrap());
        let nl = u32::from_le_bytes(h[12..16].try_into().unwrap()) as usize;
        let dl = u64::from_le_bytes(h[16..24].try_into().unwrap()) as usize;
        let body = &s.d[pos + 96..pos + 96 + nl + dl];
        out.push((kind, body[..nl].to_vec(), body[nl..].to_vec()));
        pos += (96 + nl + dl).div_ceil(SECTOR) * SECTOR;
        if kind == job::K_END || kind == job::K_FULL {
            assert!(
                s.d[pos..].iter().all(|&b| b == 0),
                "nothing after the terminator"
            );
            return out;
        }
    }
}

#[test]
fn job_runs_to_end() {
    let (mut b, mut i) =
        devs("log hi\ncopy base:words.txt w\nupper in:a.txt a-up\nfill 1000 p\nreset\nexit 3\n");
    let mut s = scratch(64);
    let d = Job::open(&mut b, &mut i, &mut s)
        .unwrap()
        .run(|_| {})
        .unwrap();
    assert_eq!((d.status, d.records, d.resets), (3, 5, 1));
    let r = records(&s);
    assert_eq!(
        r[1],
        (job::K_FILE, b"w".to_vec(), b"alpha\nbeta\n".to_vec())
    );
    assert_eq!(r[2].2, b"HELLO");
    assert_eq!(r[3].2, (0..1000).map(job::pattern).collect::<Vec<_>>());
    assert_eq!(r[5].0, job::K_END);
}

#[test]
fn disk_full_ends_with_full_record_and_no_torn_data() {
    let (mut b, mut i) = devs("log a\nfill 3000 big\nlog never\n");
    // header + log(1) + big needs 7 sectors + 1 reserved: 8 sectors is one short.
    let mut s = scratch(8);
    let e = Job::open(&mut b, &mut i, &mut s)
        .unwrap()
        .run(|_| {})
        .unwrap_err();
    assert_eq!(e, JobError::Full);
    let r = records(&s);
    assert_eq!(r.len(), 2);
    assert_eq!(r[1].0, job::K_FULL);
    let st = u32::from_le_bytes(r[1].2[..4].try_into().unwrap());
    let count = u32::from_le_bytes(r[1].2[4..].try_into().unwrap());
    assert_eq!((st, count), (96 + 3 + 3000, 1));
    // Exactly enough room succeeds: the boundary is not off by one.
    let (mut b, mut i) = devs("log a\nfill 3000 big\n");
    let mut s = scratch(10);
    Job::open(&mut b, &mut i, &mut s)
        .unwrap()
        .run(|_| {})
        .unwrap();
}

#[test]
fn full_scratch_of_two_sectors_still_terminates() {
    let (mut b, mut i) = devs("log a\n");
    let mut s = scratch(2);
    assert_eq!(
        Job::open(&mut b, &mut i, &mut s).unwrap().run(|_| {}),
        Err(JobError::Full)
    );
    assert_eq!(records(&s)[0].0, job::K_FULL);
}

#[test]
fn stale_scratch_is_refused() {
    let (mut b, mut i) = devs("log a\n");
    let mut s = scratch(16);
    Job::open(&mut b, &mut i, &mut s)
        .unwrap()
        .run(|_| {})
        .unwrap();
    let (mut b, mut i) = devs("log a\n");
    assert_eq!(
        Job::open(&mut b, &mut i, &mut s).err(),
        Some(JobError::StaleScratch)
    );
}

#[test]
fn roles_are_enforced() {
    let (mut b, mut i) = devs("log a\n");
    b.ro = false;
    assert_eq!(
        Job::open(&mut b, &mut i, &mut scratch(8)).err(),
        Some(JobError::Role("base writable"))
    );
    let (mut b, mut i) = devs("log a\n");
    let mut s = scratch(8);
    s.ro = true;
    assert_eq!(
        Job::open(&mut b, &mut i, &mut s).err(),
        Some(JobError::Role("scratch read-only"))
    );
    let (mut b, mut i) = devs("log a\n");
    std::mem::swap(&mut b, &mut i);
    assert_eq!(
        Job::open(&mut b, &mut i, &mut scratch(8)).err(),
        Some(JobError::Role("base kind"))
    );
}

#[test]
fn volume_rejects_truncation_and_corruption() {
    let (b, _) = devs("");
    let mut t = Mem {
        d: b.d[..b.d.len() - SECTOR].to_vec(),
        ro: true,
        fail_writes_after: None,
        broken: false,
    };
    assert!(matches!(
        volume::open(&mut t, false),
        Err(VolError::Truncated { .. })
    ));
    let mut c = Mem {
        d: b.d.clone(),
        ro: true,
        fail_writes_after: None,
        broken: false,
    };
    let last = c.d.len() - 1;
    c.d[last] ^= 1;
    assert_eq!(
        volume::open(&mut c, false).map(|_| ()),
        Ok(()),
        "header alone is fine"
    );
    assert_eq!(
        volume::open(&mut c, true).err(),
        Some(VolError::PayloadDigest)
    );
    let mut h = Mem {
        d: b.d.clone(),
        ro: true,
        fail_writes_after: None,
        broken: false,
    };
    h.d[20] ^= 1;
    assert_eq!(
        volume::open(&mut h, false).err(),
        Some(VolError::HeaderDigest)
    );
}

#[test]
fn write_error_mid_record_surfaces() {
    let (mut b, mut i) = devs("fill 5000 p\n");
    let mut s = scratch(64);
    s.fail_writes_after = Some(3);
    let e = Job::open(&mut b, &mut i, &mut s)
        .unwrap()
        .run(|_| {})
        .unwrap_err();
    assert_eq!(e, JobError::Io(Error::IoError));
}

#[test]
fn script_errors() {
    for (s, want) in [
        ("bogus\n", JobError::Script(1)),
        ("log a\ncopy in:nope x\n", JobError::Missing(2)),
        ("copy in:a.txt BAD\n", JobError::Script(1)),
        ("copy in:a.txt ..\n", JobError::Script(1)),
        ("fill 99999999999 x\n", JobError::Script(1)),
        ("crash\n", JobError::Crash),
    ] {
        let (mut b, mut i) = devs(s);
        let mut sc = scratch(16);
        assert_eq!(
            Job::open(&mut b, &mut i, &mut sc).unwrap().run(|_| {}),
            Err(want),
            "{s}"
        );
    }
}

#[test]
fn writer_refuses_read_only_and_non_scratch() {
    let (mut b, _) = devs("");
    assert!(Writer::open(&mut b).is_err());
}
