//! Host tests against a model NVMe controller written from the NVMe 2.0 base specification.
//! The model reads submission entries from and writes completions, data and MSI-X messages to
//! the driver's DMA area (host addresses stand in for bus addresses), and can misbehave on
//! request: wrong command id, wrong queue id, stale phase bit, no completion, no interrupt.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::process::Command;
use std::rc::Rc;
use tirol_nvme::fat::{self, Fat32};
use tirol_nvme::gpt::{self, PartDev};
use tirol_nvme::nvme::{DmaArea, Error, Irq, Nvme, QD};
use tirol_nvme::regs::*;
use tirol_nvme::sha256;
use tirol_nvme::{vfs_import, BlockIo};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    WrongCid,
    WrongSqid,
    StalePhase,
    NoCompletion,
    NoInterrupt,
}

#[derive(Default, Clone, Copy)]
struct Q {
    base: u64,
    size: u32,
    head: u32,
    tail: u32,
    phase: bool,
    cqid: u16,
    ien: bool,
    iv: u16,
}

struct Dev {
    cc: u32,
    aqa: u32,
    asq: u64,
    acq: u64,
    sq: [Q; 2],
    cq: [Q; 2],
    disk: Vec<u8>,
    mailbox: Option<u64>,
    faults: VecDeque<Fault>,
    io_commands: u32,
    resets: u32,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Dev>>);

unsafe fn rd<T: Copy>(a: u64) -> T {
    std::ptr::read_volatile(a as *const T)
}
unsafe fn wr<T>(a: u64, v: T) {
    std::ptr::write_volatile(a as *mut T, v)
}

impl Fake {
    fn new(disk: Vec<u8>) -> Self {
        assert!(disk.len() % 512 == 0);
        Fake(Rc::new(RefCell::new(Dev {
            cc: 0,
            aqa: 0,
            asq: 0,
            acq: 0,
            sq: [Q::default(); 2],
            cq: [Q::default(); 2],
            disk,
            mailbox: None,
            faults: VecDeque::new(),
            io_commands: 0,
            resets: 0,
        })))
    }
    fn fault(&self, f: Fault) {
        self.0.borrow_mut().faults.push_back(f);
    }
    fn io_commands(&self) -> u32 {
        self.0.borrow().io_commands
    }
}

impl Dev {
    fn enable(&mut self) {
        let s = (self.aqa & 0xfff) + 1;
        let c = ((self.aqa >> 16) & 0xfff) + 1;
        self.sq = [Q::default(); 2];
        self.cq = [Q::default(); 2];
        self.sq[0] = Q {
            base: self.asq,
            size: s,
            ..Q::default()
        };
        self.cq[0] = Q {
            base: self.acq,
            size: c,
            phase: true,
            ien: true,
            ..Q::default()
        };
    }

    fn run(&mut self, qid: usize) {
        while self.sq[qid].head != self.sq[qid].tail {
            let q = self.sq[qid];
            let sqe: [u32; 16] = unsafe { rd(q.base + 64 * u64::from(q.head)) };
            self.sq[qid].head = (q.head + 1) % q.size;
            let (status, dw0) = if qid == 0 {
                self.admin(&sqe)
            } else {
                self.io_commands += 1;
                self.io(&sqe)
            };
            let fault = if qid == 1 || sqe[0] & 0xff == 0x06 {
                // Faults target I/O commands and identify only, never queue creation.
                self.faults.pop_front()
            } else {
                None
            };
            self.complete(qid, (sqe[0] >> 16) as u16, status, dw0, fault);
        }
    }

    fn complete(&mut self, sqid: usize, cid: u16, status: u16, dw0: u32, fault: Option<Fault>) {
        if fault == Some(Fault::NoCompletion) {
            return;
        }
        let cqid = usize::from(self.sq[sqid].cqid);
        let c = self.cq[cqid];
        let cid = if fault == Some(Fault::WrongCid) {
            cid.wrapping_add(1)
        } else {
            cid
        };
        let sqid_f = if fault == Some(Fault::WrongSqid) {
            sqid as u32 ^ 1
        } else {
            sqid as u32
        };
        let stale = fault == Some(Fault::StalePhase);
        let phase = if stale { !c.phase } else { c.phase };
        let e = [
            dw0,
            0,
            self.sq[sqid].head | (sqid_f << 16),
            u32::from(cid) | (u32::from(phase) << 16) | (u32::from(status) << 17),
        ];
        unsafe { wr(c.base + 16 * u64::from(c.tail), e) };
        if !stale {
            self.cq[cqid].tail = (c.tail + 1) % c.size;
            if self.cq[cqid].tail == 0 {
                self.cq[cqid].phase = !c.phase;
            }
        }
        if let (Some(mb), true) = (self.mailbox, c.ien) {
            if fault != Some(Fault::NoInterrupt) {
                unsafe { wr(mb + 4 * u64::from(c.iv), Irq::message(c.iv)) };
            }
        }
    }

    fn admin(&mut self, s: &[u32; 16]) -> (u16, u32) {
        let prp = u64::from(s[6]) | (u64::from(s[7]) << 32);
        match s[0] & 0xff {
            0x06 => {
                let mut page = [0u8; 4096];
                match s[10] & 0xff {
                    1 => {
                        page[0..2].copy_from_slice(&0x1b36u16.to_le_bytes());
                        page[4..14].copy_from_slice(b"model-sn01");
                        page[24..34].copy_from_slice(b"model-ctrl");
                        page[516..520].copy_from_slice(&1u32.to_le_bytes());
                    }
                    0 if s[1] == 1 => {
                        let n = (self.disk.len() / 512) as u64;
                        page[0..8].copy_from_slice(&n.to_le_bytes());
                        page[8..16].copy_from_slice(&n.to_le_bytes());
                        page[130] = 9;
                    }
                    _ => return (0x0b, 0),
                }
                unsafe { wr(prp, page) };
                (0, 0)
            }
            0x05 => {
                let qid = (s[10] & 0xffff) as usize;
                if qid != 1 {
                    return (0x101, 0);
                }
                self.cq[1] = Q {
                    base: prp,
                    size: (s[10] >> 16) + 1,
                    phase: true,
                    ien: s[11] & 2 != 0,
                    iv: (s[11] >> 16) as u16,
                    ..Q::default()
                };
                (0, 0)
            }
            0x01 => {
                let qid = (s[10] & 0xffff) as usize;
                if qid != 1 || (s[11] >> 16) != 1 {
                    return (0x101, 0);
                }
                self.sq[1] = Q {
                    base: prp,
                    size: (s[10] >> 16) + 1,
                    cqid: 1,
                    ..Q::default()
                };
                (0, 0)
            }
            _ => (0x01, 0),
        }
    }

    fn io(&mut self, s: &[u32; 16]) -> (u16, u32) {
        let prp = u64::from(s[6]) | (u64::from(s[7]) << 32);
        let slba = u64::from(s[10]) | (u64::from(s[11]) << 32);
        let n = u64::from(s[12] & 0xffff) + 1;
        let blocks = (self.disk.len() / 512) as u64;
        let op = s[0] & 0xff;
        if op == 0 {
            return (0, 0);
        }
        if slba + n > blocks {
            return (0x80, 0);
        }
        if n * 512 > 4096 {
            return (0x02, 0); // invalid field: more than one PRP page
        }
        let (a, len) = ((slba * 512) as usize, (n * 512) as usize);
        match op {
            0x02 => unsafe {
                std::ptr::copy_nonoverlapping(self.disk[a..].as_ptr(), prp as *mut u8, len)
            },
            0x01 => unsafe {
                std::ptr::copy_nonoverlapping(prp as *const u8, self.disk[a..].as_mut_ptr(), len)
            },
            _ => return (0x01, 0),
        }
        (0, 0)
    }
}

impl Regs for Fake {
    fn read32(&mut self, off: usize) -> u32 {
        let d = self.0.borrow();
        match off {
            CAP => 63 | (1 << 24),
            0x04 => 1 << 5, // CSS: NVM command set (bit 37)
            VS => 0x0002_0000,
            CC => d.cc,
            CSTS => d.cc & CC_EN,
            AQA => d.aqa,
            _ => 0,
        }
    }
    fn write32(&mut self, off: usize, v: u32) {
        let mut d = self.0.borrow_mut();
        match off {
            CC => {
                let was = d.cc & CC_EN;
                d.cc = v;
                if was == 0 && v & CC_EN != 0 {
                    d.enable();
                } else if was != 0 && v & CC_EN == 0 {
                    d.resets += 1;
                }
            }
            AQA => d.aqa = v,
            ASQ => d.asq = (d.asq & !0xffff_ffff) | u64::from(v),
            0x2c => d.asq = (d.asq & 0xffff_ffff) | (u64::from(v) << 32),
            ACQ => d.acq = (d.acq & !0xffff_ffff) | u64::from(v),
            0x34 => d.acq = (d.acq & 0xffff_ffff) | (u64::from(v) << 32),
            INTMS => {}
            o if o >= DOORBELL => {
                let i = (o - DOORBELL) / 4;
                let (q, is_cq) = (i / 2, i % 2 == 1);
                if q < 2 {
                    if is_cq {
                        d.cq[q].head = v;
                    } else {
                        d.sq[q].tail = v;
                        d.run(q);
                    }
                }
            }
            _ => {}
        }
    }
}

fn area() -> *mut DmaArea {
    Box::leak(Box::new(DmaArea::new()))
}

fn nvme(f: &Fake, irq: Irq) -> Result<Nvme<Fake>, Error> {
    let a = area();
    if irq == Irq::Msix {
        f.0.borrow_mut().mailbox = Some(Nvme::<Fake>::mailbox_addr(a as u64, 0));
    }
    let mut d = unsafe { Nvme::init(f.clone(), a, a as u64, irq) }?;
    d.poll_limit = 2000;
    Ok(d)
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| (i.wrapping_mul(131) ^ (i >> 9)) as u8)
        .collect()
}

#[test]
fn identify_read_write_flush_poll_and_msix() {
    for irq in [Irq::Poll, Irq::Msix] {
        let f = Fake::new(pattern(64 * 512));
        let mut d = nvme(&f, irq).unwrap();
        assert_eq!(d.info.vid, 0x1b36);
        assert_eq!(d.blocks(), 64);
        assert_eq!(d.block_size(), 512);
        let mut b = vec![0u8; 3 * 4096 + 512]; // four commands, crossing pages
        d.read(3, &mut b).unwrap();
        assert_eq!(b, pattern(64 * 512)[3 * 512..3 * 512 + b.len()]);
        let w: Vec<u8> = (0..1024).map(|i| (i % 251) as u8).collect();
        d.write(60, &w).unwrap();
        d.flush().unwrap();
        let mut r = vec![0u8; 1024];
        d.read(60, &mut r).unwrap();
        assert_eq!(r, w);
        assert_eq!(f.0.borrow().disk[60 * 512..61 * 512], w[..512]);
        if irq == Irq::Msix {
            assert_eq!(d.stats.interrupts, d.stats.commands);
        } else {
            assert_eq!(d.stats.interrupts, 0);
        }
    }
}

#[test]
fn phase_flips_across_many_wraps() {
    let f = Fake::new(pattern(8 * 512));
    let mut d = nvme(&f, Irq::Msix).unwrap();
    let mut b = [0u8; 512];
    for i in 0..(5 * QD as u64 + 3) {
        d.read(i % 8, &mut b).unwrap();
        assert_eq!(b[..], pattern(8 * 512)[(i % 8) as usize * 512..][..512]);
    }
}

fn rejected(fault: Fault, irq: Irq, want: fn(Error) -> bool) {
    let f = Fake::new(pattern(16 * 512));
    let mut d = nvme(&f, irq).unwrap();
    let mut b = [0x5au8; 512];
    f.fault(fault);
    let r = d.read(2, &mut b);
    assert!(matches!(r, Err(e) if want(e)), "{fault:?}: got {r:?}");
    assert!(
        b.iter().all(|&x| x == 0x5a),
        "{fault:?}: data returned with an error"
    );
    assert!(d.needs_recover());
    assert_eq!(d.read(2, &mut b), Err(Error::NeedsRecover));
    d.recover().unwrap();
    d.read(2, &mut b).unwrap();
    assert_eq!(b[..], pattern(16 * 512)[1024..1536]);
    assert_eq!(f.0.borrow().resets, 1);
}

#[test]
fn completion_with_wrong_command_id_is_rejected() {
    for irq in [Irq::Poll, Irq::Msix] {
        rejected(
            Fault::WrongCid,
            irq,
            |e| matches!(e, Error::BadCompletion { cid, want_cid, .. } if cid == want_cid + 1),
        );
    }
}

#[test]
fn completion_with_wrong_queue_id_is_rejected() {
    rejected(Fault::WrongSqid, Irq::Poll, |e| {
        matches!(
            e,
            Error::BadCompletion {
                sqid: 0,
                want_sqid: 1,
                ..
            }
        )
    });
}

#[test]
fn completion_with_stale_phase_is_rejected() {
    for irq in [Irq::Poll, Irq::Msix] {
        rejected(Fault::StalePhase, irq, |e| {
            matches!(e, Error::StalePhase { .. })
        });
    }
}

#[test]
fn stale_phase_after_a_wrap_is_rejected() {
    // After the queue wraps the current phase is 0; an entry left with phase 1 is stale.
    let f = Fake::new(pattern(16 * 512));
    let mut d = nvme(&f, Irq::Poll).unwrap();
    let mut b = [0u8; 512];
    for _ in 0..QD + 2 {
        d.read(1, &mut b).unwrap();
    }
    let mut b = [0x5au8; 512];
    f.fault(Fault::StalePhase);
    assert!(matches!(d.read(1, &mut b), Err(Error::StalePhase { .. })));
    assert!(b.iter().all(|&x| x == 0x5a));
}

#[test]
fn missing_completion_and_missing_interrupt() {
    rejected(Fault::NoCompletion, Irq::Poll, |e| e == Error::Timeout);
    rejected(Fault::NoInterrupt, Irq::Msix, |e| {
        e == Error::NoInterrupt { vector: 1 }
    });
}

#[test]
fn bad_identify_completion_fails_init() {
    let f = Fake::new(pattern(16 * 512));
    f.fault(Fault::WrongCid);
    assert!(matches!(
        nvme(&f, Irq::Poll),
        Err(Error::BadCompletion { .. })
    ));
}

#[test]
fn short_read_is_an_error_not_data() {
    let f = Fake::new(pattern(16 * 512));
    let mut d = nvme(&f, Irq::Msix).unwrap();
    let before = f.io_commands();
    let mut b = [0x5au8; 1024];
    // Driver: the request runs one block past the namespace, refused before submission.
    assert_eq!(d.read(15, &mut b), Err(Error::Range));
    assert_eq!(f.io_commands(), before);
    assert_eq!(d.read(0, &mut b[..100]), Err(Error::Range));
    assert_eq!(d.read(0, &mut b[..0]), Err(Error::Range));
    assert_eq!(d.read(u64::MAX, &mut b[..512]), Err(Error::Range));
    // Device: the same read without the driver's bound gets LBA Out of Range.
    assert_eq!(
        d.diag_read_unchecked(15, &mut b),
        Err(Error::Status { sct: 0, sc: 0x80 })
    );
    assert!(b.iter().all(|&x| x == 0x5a));
    // A status error leaves the device usable.
    assert!(!d.needs_recover());
    d.read(15, &mut b[..512]).unwrap();
    assert_eq!(b[..512], pattern(16 * 512)[15 * 512..]);
}

// ----- GPT, FAT32 and VFS over the model controller, on images from tools/mkdisk.py

fn image(fault: &str) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ec02-host-{}-{n}-{fault}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let kernel: Vec<u8> = (0..70_001u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let here = env!("CARGO_MANIFEST_DIR");
    let kp = dir.join("kernel.bin");
    std::fs::write(&kp, &kernel).unwrap();
    let out = dir.join("disk.img");
    let st = Command::new("python3")
        .arg("-I")
        .arg(format!("{here}/tools/mkdisk.py"))
        .arg(&out)
        .arg("--kernel")
        .arg(&kp)
        .arg("--hello")
        .arg(format!("{here}/vectors/hello.txt"))
        .arg("--fault")
        .arg(fault)
        .output()
        .unwrap();
    assert!(
        st.status.success(),
        "{}",
        String::from_utf8_lossy(&st.stderr)
    );
    let img = std::fs::read(&out).unwrap();
    let hello = std::fs::read(format!("{here}/vectors/hello.txt")).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    (img, kernel, hello)
}

fn read_all(fs: &Fat32, d: &mut impl BlockIo, path: &[u8]) -> Result<Vec<u8>, fat::Error> {
    let e = fs.lookup(d, path)?;
    let mut v = Vec::new();
    fs.read_file(d, &e, |c| v.extend_from_slice(c))?;
    Ok(v)
}

#[test]
fn gpt_esp_and_known_files() {
    let (img, kernel, hello) = image("none");
    let f = Fake::new(img);
    let mut d = nvme(&f, Irq::Msix).unwrap();
    let h = gpt::header(&mut d).unwrap();
    assert_eq!(h.entries, 128);
    let esp = gpt::find(&mut d, &h, &gpt::ESP).unwrap();
    assert_eq!((esp.first_lba, esp.last_lba), (2048, 2048 + 81920 - 1));
    let mut pd = PartDev::new(&mut d, &esp);
    let fs = Fat32::mount(&mut pd).unwrap();
    let k = read_all(&fs, &mut pd, b"/tirol/kernel.elf").unwrap();
    assert_eq!(sha256::digest(&k), sha256::digest(&kernel));
    assert_eq!(read_all(&fs, &mut pd, b"/TIROL/HELLO.TXT").unwrap(), hello);
    let man = read_all(&fs, &mut pd, b"/TIROL/MANIFEST.TXT").unwrap();
    assert!(String::from_utf8(man)
        .unwrap()
        .contains("70001 /TIROL/KERNEL.ELF"));
    assert_eq!(
        read_all(&fs, &mut pd, b"/TIROL/NOPE.TXT"),
        Err(fat::Error::NotFound)
    );
    assert_eq!(
        read_all(&fs, &mut pd, b"/TIROL"),
        Err(fat::Error::IsADirectory)
    );
    assert_eq!(
        read_all(&fs, &mut pd, b"/TIROL/HELLO.TXT/X"),
        Err(fat::Error::NotADirectory)
    );
    assert_eq!(
        read_all(&fs, &mut pd, b"/TOOLONGNAME"),
        Err(fat::Error::BadName)
    );
    // The partition view is bounded: reading past the ESP is refused.
    let n = pd.blocks();
    assert_eq!(pd.read(n, &mut [0u8; 512]), Err(Error::Range));
}

#[test]
fn corrupt_gpt_header_is_refused() {
    let (img, _, _) = image("gpt-crc");
    let mut d = nvme(&Fake::new(img), Irq::Poll).unwrap();
    assert_eq!(gpt::header(&mut d), Err(gpt::Error::BadHeaderCrc));
}

#[test]
fn truncated_disk_is_refused() {
    let (img, _, _) = image("truncate");
    let mut d = nvme(&Fake::new(img), Irq::Poll).unwrap();
    assert_eq!(gpt::header(&mut d), Err(gpt::Error::OutsideDisk));
}

#[test]
fn corrupt_entry_array_is_refused() {
    let (mut img, _, _) = image("none");
    img[2 * 512 + 40] ^= 1; // ESP first LBA, CRC not updated
    let mut d = nvme(&Fake::new(img), Irq::Poll).unwrap();
    let h = gpt::header(&mut d).unwrap();
    assert!(matches!(
        gpt::find(&mut d, &h, &gpt::ESP),
        Err(gpt::Error::BadEntriesCrc | gpt::Error::BadPartition)
    ));
}

#[test]
fn short_cluster_chain_delivers_no_bytes() {
    let (img, _, _) = image("short-chain");
    let f = Fake::new(img);
    let mut d = nvme(&f, Irq::Poll).unwrap();
    let h = gpt::header(&mut d).unwrap();
    let esp = gpt::find(&mut d, &h, &gpt::ESP).unwrap();
    let mut pd = PartDev::new(&mut d, &esp);
    let fs = Fat32::mount(&mut pd).unwrap();
    let e = fs.lookup(&mut pd, b"/TIROL/KERNEL.ELF").unwrap();
    let mut got = 0usize;
    let r = fs.read_file(&mut pd, &e, |c| got += c.len());
    assert!(matches!(r, Err(fat::Error::ShortChain { .. })), "{r:?}");
    assert_eq!(got, 0, "bytes of a short file reached the caller");
}

#[test]
fn corrupt_data_changes_the_digest() {
    let (img, kernel, _) = image("corrupt-data");
    let mut d = nvme(&Fake::new(img), Irq::Poll).unwrap();
    let h = gpt::header(&mut d).unwrap();
    let esp = gpt::find(&mut d, &h, &gpt::ESP).unwrap();
    let mut pd = PartDev::new(&mut d, &esp);
    let fs = Fat32::mount(&mut pd).unwrap();
    let k = read_all(&fs, &mut pd, b"/TIROL/KERNEL.ELF").unwrap();
    assert_eq!(k.len(), kernel.len());
    assert_ne!(sha256::digest(&k), sha256::digest(&kernel));
}

#[test]
fn vfs_import_and_refusals() {
    use tirol_vfs::consts::{AT_FDCWD, O_RDONLY};
    for fault in ["none", "short-chain"] {
        let (img, _, hello) = image(fault);
        let mut d = nvme(&Fake::new(img), Irq::Msix).unwrap();
        let h = gpt::header(&mut d).unwrap();
        let esp = gpt::find(&mut d, &h, &gpt::ESP).unwrap();
        let mut pd = PartDev::new(&mut d, &esp);
        let fs = Fat32::mount(&mut pd).unwrap();
        let mut vfs = Box::new(tirol_vfs::Vfs::new());
        let mut p = vfs.new_proc();
        vfs.mkdir(&mut p, AT_FDCWD, b"/disk", 0o755).unwrap();
        let e = fs.lookup(&mut pd, b"/TIROL/HELLO.TXT").unwrap();
        vfs_import::import(&fs, &mut pd, &e, &mut vfs, &mut p, b"/disk/hello.txt").unwrap();
        let fd = vfs
            .open(&mut p, AT_FDCWD, b"/disk/hello.txt", O_RDONLY, 0)
            .unwrap();
        let mut back = vec![0u8; hello.len() + 10];
        let n = vfs.read(&mut p, fd, &mut back).unwrap();
        assert_eq!(&back[..n], &hello[..]);
        let k = fs.lookup(&mut pd, b"/TIROL/KERNEL.ELF").unwrap();
        let r = vfs_import::import(&fs, &mut pd, &k, &mut vfs, &mut p, b"/disk/kernel");
        if fault == "none" {
            assert_eq!(r, Err(vfs_import::Error::TooBig(70_001)));
        } else {
            assert!(matches!(r, Err(vfs_import::Error::TooBig(_))));
        }
    }
}

#[test]
fn vfs_import_of_a_short_file_creates_nothing() {
    use tirol_vfs::consts::{AT_FDCWD, O_RDONLY};
    let (mut img, _, _) = image("none");
    // Cut HELLO.TXT's chain (5 clusters of 512 bytes) after its first cluster.
    let hello = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/hello.txt")).unwrap();
    let at = img.windows(64).position(|w| w == &hello[..64]).unwrap();
    let esp0 = 2048 * 512;
    let f = Fake::new(img.clone());
    let mut d = nvme(&f, Irq::Poll).unwrap();
    let h = gpt::header(&mut d).unwrap();
    let esp = gpt::find(&mut d, &h, &gpt::ESP).unwrap();
    let mut pd = PartDev::new(&mut d, &esp);
    let fs = Fat32::mount(&mut pd).unwrap();
    let e = fs.lookup(&mut pd, b"/TIROL/HELLO.TXT").unwrap();
    // Locate the FAT entry of HELLO's first cluster from the boot sector fields.
    let bs = &img[esp0..esp0 + 512];
    let reserved = u16::from_le_bytes([bs[14], bs[15]]) as usize;
    let fatsz = u32::from_le_bytes([bs[36], bs[37], bs[38], bs[39]]) as usize;
    let data = esp0 + (reserved + 2 * fatsz) * 512;
    assert_eq!(data + (e.cluster as usize - 2) * 512, at);
    for k in 0..2 {
        let o = esp0 + (reserved + k * fatsz) * 512 + 4 * e.cluster as usize;
        img[o..o + 4].copy_from_slice(&0x0fff_ffffu32.to_le_bytes());
    }
    let mut d = nvme(&Fake::new(img), Irq::Poll).unwrap();
    let mut pd = PartDev::new(&mut d, &esp);
    let mut vfs = Box::new(tirol_vfs::Vfs::new());
    let mut p = vfs.new_proc();
    vfs.mkdir(&mut p, AT_FDCWD, b"/disk", 0o755).unwrap();
    let r = vfs_import::import(&fs, &mut pd, &e, &mut vfs, &mut p, b"/disk/hello.txt");
    assert_eq!(
        r,
        Err(vfs_import::Error::Fat(fat::Error::ShortChain {
            have: 1,
            want: 5
        }))
    );
    assert!(vfs
        .open(&mut p, AT_FDCWD, b"/disk/hello.txt", O_RDONLY, 0)
        .is_err());
}

#[test]
fn checksums_and_names() {
    assert_eq!(gpt::crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(
        sha256::digest(b"abc")[..4],
        [0xba, 0x78, 0x16, 0xbf],
        "FIPS 180-4 example"
    );
    assert_eq!(&fat::short_name(b"kernel.elf").unwrap(), b"KERNEL  ELF");
    assert_eq!(&fat::short_name(b"TIROL").unwrap(), b"TIROL      ");
    for bad in [&b""[..], b".x", b"a.b.c", b"abcdefghi", b"a.abcd", b"a b"] {
        assert_eq!(fat::short_name(bad), Err(fat::Error::BadName), "{bad:?}");
    }
}

#[test]
fn clock_bounds_the_wait_not_the_spin_count() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use tirol_nvme::nvme::Clock;
    static T: AtomicU64 = AtomicU64::new(0);
    fn now() -> u64 {
        T.fetch_add(1, Ordering::Relaxed)
    }
    let f = Fake::new(pattern(16 * 512));
    let a = area();
    f.0.borrow_mut().mailbox = Some(Nvme::<Fake>::mailbox_addr(a as u64, 0));
    let clock = Clock { now, ticks: 50_000 };
    let mut d =
        unsafe { Nvme::init_timed(f.clone(), a, a as u64, Irq::Msix, Some(clock)) }.unwrap();
    d.poll_limit = 1; // ignored while a clock is set
    let mut b = [0u8; 512];
    d.read(0, &mut b).unwrap();
    f.fault(Fault::NoInterrupt);
    let t0 = T.load(Ordering::Relaxed);
    assert_eq!(d.read(0, &mut b), Err(Error::NoInterrupt { vector: 1 }));
    assert!(
        T.load(Ordering::Relaxed) - t0 > 50_000,
        "gave up before the deadline"
    );
}
