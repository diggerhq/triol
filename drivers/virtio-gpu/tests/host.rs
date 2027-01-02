//! Host tests: the driver against a fake virtio-gpu that reads the real split ring from host
//! memory (the DMA area's host address stands in for its guest physical one).
use tirol_virtio_gpu::gpu::{DmaArea, Error, Gpu, Surface};
use tirol_virtio_gpu::proto::{self as p, MemEntry};
use tirol_virtio_gpu::transport::{Transport, TransportError, S_FEATURES_OK};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    /// Complete with a used length shorter than the response header.
    ShortUsed,
    /// Never complete.
    Hang,
    /// Report descriptor 5 as used.
    WrongId,
}

struct Fake {
    status: u8,
    features: u64,
    offered: u64,
    q: Option<(u64, u64, u64)>,
    last_avail: u16,
    used_idx: u16,
    mode: Mode,
    capsets: Vec<u32>,
    submission: Vec<u8>,
    log: Vec<u32>,
    /// Resources created 2D: (id, width, height).
    res: Vec<(u32, u32, u32)>,
}

impl Fake {
    fn new(offered: u64, capsets: &[u32]) -> Self {
        Fake {
            status: 0,
            features: 0,
            offered,
            q: None,
            last_avail: 0,
            used_idx: 0,
            mode: Mode::Normal,
            capsets: capsets.to_vec(),
            submission: vec![],
            log: vec![],
            res: vec![],
        }
    }
}

unsafe fn rd(a: u64, n: usize) -> Vec<u8> {
    std::slice::from_raw_parts(a as *const u8, n).to_vec()
}
unsafe fn wr(a: u64, b: &[u8]) {
    std::ptr::copy_nonoverlapping(b.as_ptr(), a as *mut u8, b.len())
}
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

impl Fake {
    fn respond(&mut self, req: &[u8]) -> Vec<u8> {
        let ty = le32(req, 0);
        self.log.push(ty);
        let mut r = vec![0u8; p::HDR];
        let set = |r: &mut Vec<u8>, t: u32| r[..4].copy_from_slice(&t.to_le_bytes());
        match ty {
            p::CMD_GET_CAPSET_INFO => {
                let i = le32(req, p::HDR) as usize;
                set(&mut r, p::RESP_OK_CAPSET_INFO);
                for v in [self.capsets[i], 0, 160, 0] {
                    r.extend_from_slice(&v.to_le_bytes());
                }
            }
            p::CMD_GET_DISPLAY_INFO => {
                set(&mut r, p::RESP_OK_DISPLAY_INFO);
                r.resize(p::DISPLAY_INFO_LEN, 0);
                r[p::HDR + 8..p::HDR + 12].copy_from_slice(&64u32.to_le_bytes());
                r[p::HDR + 12..p::HDR + 16].copy_from_slice(&32u32.to_le_bytes());
                r[p::HDR + 16] = 1;
            }
            p::CMD_RESOURCE_CREATE_2D => {
                let (id, w, h) = (le32(req, 24), le32(req, 32), le32(req, 36));
                if id == 0 || self.res.iter().any(|r| r.0 == id) {
                    set(&mut r, p::RESP_ERR_INVALID_RESOURCE_ID);
                } else {
                    self.res.push((id, w, h));
                    set(&mut r, p::RESP_OK_NODATA);
                }
            }
            0x0207 => {
                self.submission = req.to_vec();
                if le32(req, 16) != 0x01020304 {
                    set(&mut r, p::RESP_ERR_INVALID_CONTEXT_ID);
                } else {
                    set(&mut r, p::RESP_OK_NODATA);
                }
            }
            p::CMD_CTX_CREATE => {
                let capset = le32(req, p::HDR + 4);
                let t = if self.capsets.contains(&capset) {
                    p::RESP_OK_NODATA
                } else {
                    p::RESP_ERR_INVALID_PARAMETER
                };
                set(&mut r, t);
            }
            _ => set(&mut r, p::RESP_OK_NODATA),
        }
        r
    }

    fn service(&mut self) {
        let Some((desc, avail, used)) = self.q else {
            return;
        };
        if self.mode == Mode::Hang {
            return;
        }
        unsafe {
            let a = rd(avail, 4 + 2 * 8);
            let idx = u16::from_le_bytes([a[2], a[3]]);
            while self.last_avail != idx {
                let slot = (self.last_avail % 8) as usize;
                let head = u16::from_le_bytes([a[4 + 2 * slot], a[5 + 2 * slot]]) as u64;
                let d0 = rd(desc + 16 * head, 16);
                let next = u16::from_le_bytes([d0[14], d0[15]]) as u64;
                let d1 = rd(desc + 16 * next, 16);
                let req = rd(
                    u64::from_le_bytes(d0[..8].try_into().unwrap()),
                    le32(&d0, 8) as usize,
                );
                assert_eq!(
                    u16::from_le_bytes([d1[12], d1[13]]) & 2,
                    2,
                    "response must be writable"
                );
                let resp = self.respond(&req);
                wr(u64::from_le_bytes(d1[..8].try_into().unwrap()), &resp);
                let e = (self.used_idx % 8) as u64;
                let id: u32 = if self.mode == Mode::WrongId {
                    5
                } else {
                    head as u32
                };
                let len: u32 = if self.mode == Mode::ShortUsed {
                    8
                } else {
                    resp.len() as u32
                };
                wr(used + 4 + 8 * e, &id.to_le_bytes());
                wr(used + 8 + 8 * e, &len.to_le_bytes());
                self.used_idx = self.used_idx.wrapping_add(1);
                wr(used + 2, &self.used_idx.to_le_bytes());
                self.last_avail = self.last_avail.wrapping_add(1);
            }
        }
    }
}

impl Transport for Fake {
    fn device_id(&mut self) -> u32 {
        16
    }
    fn reset(&mut self) {
        self.status = 0;
        self.q = None;
    }
    fn status(&mut self) -> u8 {
        self.status
    }
    fn set_status(&mut self, s: u8) {
        self.status = s;
        if s & S_FEATURES_OK != 0 && self.features & !self.offered != 0 {
            self.status &= !S_FEATURES_OK;
        }
    }
    fn device_features(&mut self) -> u64 {
        self.offered
    }
    fn set_driver_features(&mut self, f: u64) {
        self.features = f;
    }
    fn queue_max(&mut self, _q: u16) -> u16 {
        64
    }
    fn setup_queue(
        &mut self,
        q: u16,
        size: u16,
        d: u64,
        a: u64,
        u: u64,
    ) -> Result<(), TransportError> {
        assert_eq!((q, size), (0, 8));
        assert_eq!(d % 16, 0);
        self.q = Some((d, a, u));
        Ok(())
    }
    fn notify(&mut self, _q: u16) {
        self.service();
    }
    fn config32(&mut self, off: usize) -> u32 {
        match off {
            8 => 1,
            12 => self.capsets.len() as u32,
            _ => 0,
        }
    }
    fn shm(&self, _id: u8) -> Option<(u64, u64)> {
        None
    }
}

const ALL: u64 = p::F_VERSION_1 | p::F_VIRGL | p::F_RESOURCE_BLOB | p::F_CONTEXT_INIT;

fn gpu(f: Fake, dma: &mut Box<DmaArea>) -> Result<Gpu<Fake>, Error> {
    let a: *mut DmaArea = &mut **dma;
    unsafe { Gpu::init(f, a, a as u64, ALL) }
}

#[test]
fn init_negotiates_and_loads_capsets() {
    let mut dma = Box::new(DmaArea::new());
    let g = gpu(
        Fake::new(ALL, &[p::CAPSET_VIRGL, p::CAPSET_VENUS]),
        &mut dma,
    )
    .unwrap();
    assert_eq!(g.features, ALL);
    assert_eq!(g.num_capsets, 2);
    assert!(g.capset(p::CAPSET_VENUS).is_some());
}

#[test]
fn submit_checks_context_and_framing_through_the_ring() {
    let mut dma = Box::new(DmaArea::new());
    let mut g = gpu(Fake::new(ALL, &[p::CAPSET_VENUS]), &mut dma).unwrap();
    let ctx = 0x01020304;
    g.ctx_create(ctx, p::CAPSET_VENUS, b"test").unwrap();
    let words = [10, 20, 30, 40, 50, 60, 70, 80];
    assert_eq!(
        g.submit_3d(2, &words),
        Err(Error::Device(p::RESP_ERR_INVALID_CONTEXT_ID))
    );
    g.submit_3d(ctx, &words).unwrap();
    let mut expected = [0u8; 40];
    expected[..2].copy_from_slice(&[7, 2]);
    expected[16..20].copy_from_slice(&[4, 3, 2, 1]);
    expected[24] = 8;
    expected[32..].copy_from_slice(&words);
    assert_eq!(g.transport().submission, expected);
    g.submit_3d(ctx, &[0x5a; 4064]).unwrap();
    let req = &g.transport().submission;
    assert_eq!(req.len(), 4096);
    assert_eq!(le32(req, 24), 4064);
    assert_eq!(req[32..], [0x5a; 4064]);
}

#[test]
fn invalid_submissions_never_reach_the_queue() {
    let mut dma = Box::new(DmaArea::new());
    let mut g = gpu(Fake::new(ALL, &[p::CAPSET_VENUS]), &mut dma).unwrap();
    let n = g.stats.commands;
    for (ctx, stream) in [(0, &[1; 4][..]), (1, &[]), (1, &[1; 5])] {
        assert_eq!(
            g.submit_3d(ctx, stream),
            Err(Error::Wire(p::WireError::Range))
        );
    }
    assert_eq!(
        g.submit_3d(1, &[1; 4068]),
        Err(Error::Wire(p::WireError::Space))
    );
    assert_eq!(g.stats.commands, n);
    let mut dma2 = Box::new(DmaArea::new());
    let mut plain = gpu(Fake::new(p::F_VERSION_1, &[]), &mut dma2).unwrap();
    let n = plain.stats.commands;
    assert_eq!(
        plain.submit_3d(1, &[1; 4]),
        Err(Error::Unsupported("submit-3d"))
    );
    assert_eq!(plain.stats.commands, n);
}

#[test]
fn legacy_device_is_refused() {
    let mut dma = Box::new(DmaArea::new());
    assert!(matches!(
        gpu(Fake::new(p::F_VIRGL, &[]), &mut dma),
        Err(Error::Features(_))
    ));
}

#[test]
fn scanout_sequence_and_device_errors() {
    let mut dma = Box::new(DmaArea::new());
    let mut g = gpu(Fake::new(p::F_VERSION_1, &[]), &mut dma).unwrap();
    let m = g.display_info().unwrap();
    assert_eq!((m[0].r.w, m[0].r.h, m[0].enabled), (64, 32, true));
    let s = Surface::new(64, 32, 256).unwrap();
    let fb = vec![0u8; 64 * 32 * 4];
    let be = MemEntry {
        addr: fb.as_ptr() as u64,
        len: fb.len() as u32,
    };
    g.scanout_2d(0, 1, &s, be).unwrap();
    let log = &g.transport().log;
    assert_eq!(
        log[log.len() - 5..],
        [
            p::CMD_RESOURCE_CREATE_2D,
            p::CMD_RESOURCE_ATTACH_BACKING,
            p::CMD_SET_SCANOUT,
            p::CMD_TRANSFER_TO_HOST_2D,
            p::CMD_RESOURCE_FLUSH
        ]
    );
    // A device error leaves the driver usable.
    assert_eq!(
        g.create_2d(1, &s),
        Err(Error::Device(p::RESP_ERR_INVALID_RESOURCE_ID))
    );
    g.create_2d(2, &s).unwrap();
    assert_eq!(g.stats.device_errors, 1);
    // Backing smaller than the surface never reaches the device.
    let n = g.stats.commands;
    let small = MemEntry {
        addr: fb.as_ptr() as u64,
        len: 100,
    };
    assert_eq!(g.attach_backing(2, &[small], s.bytes()), Err(Error::Range));
    assert_eq!(g.set_scanout(1, 2, s.rect()), Err(Error::Range));
    assert_eq!(g.stats.commands, n);
}

#[test]
fn stride_must_be_packed() {
    if cfg!(feature = "wrong-stride") {
        return; // the negative control build skips this check on purpose
    }
    assert_eq!(
        Surface::new(64, 32, 320),
        Err(Error::Stride {
            width: 64,
            stride: 320
        })
    );
    assert_eq!(
        Surface::new(64, 32, 200),
        Err(Error::Stride {
            width: 64,
            stride: 200
        })
    );
    assert_eq!(Surface::new(0, 32, 0), Err(Error::Range));
    assert_eq!(Surface::new(u32::MAX, 1, 0), Err(Error::Range));
    assert!(Surface::new(64, 32, 256).is_ok());
}

#[test]
fn contexts_require_an_advertised_capset() {
    let mut dma = Box::new(DmaArea::new());
    let mut g = gpu(Fake::new(ALL, &[p::CAPSET_VENUS]), &mut dma).unwrap();
    g.ctx_create(1, p::CAPSET_VENUS, b"v").unwrap();
    let n = g.stats.commands;
    assert_eq!(
        g.ctx_create(2, p::CAPSET_CROSS_DOMAIN, b"x"),
        Err(Error::Unsupported("cross-domain"))
    );
    assert_eq!(
        g.ctx_create(2, 0x7f, b"x"),
        Err(Error::Unsupported("capset"))
    );
    assert_eq!(g.stats.commands, n);
    assert_eq!(
        g.ctx_create_unchecked(2, 0x7f, b"x"),
        Err(Error::Device(p::RESP_ERR_INVALID_PARAMETER))
    );
    assert_eq!(
        g.ctx_create_unchecked(0, p::CAPSET_VENUS, b"x"),
        Err(Error::Range)
    );
}

#[test]
fn no_context_init_means_unsupported() {
    let mut dma = Box::new(DmaArea::new());
    let mut g = gpu(Fake::new(p::F_VERSION_1, &[p::CAPSET_VENUS]), &mut dma).unwrap();
    assert_eq!(
        g.ctx_create(1, p::CAPSET_VENUS, b"v"),
        Err(Error::Unsupported("venus"))
    );
    let mem = [MemEntry {
        addr: 0x1000,
        len: 4096,
    }];
    assert_eq!(
        g.create_guest_blob(0, 1, &mem, 4096),
        Err(Error::Unsupported("resource-blob"))
    );
    assert_eq!(g.map_blob(1, 0), Err(Error::Unsupported("hostmem")));
}

fn broken_after(mode: Mode) -> Error {
    let mut dma = Box::new(DmaArea::new());
    let mut g = gpu(Fake::new(p::F_VERSION_1, &[]), &mut dma).unwrap();
    g.transport().mode = mode;
    let e = g.display_info().unwrap_err();
    g.transport().mode = Mode::Normal;
    assert_eq!(g.display_info().unwrap_err(), Error::Broken);
    e
}

#[test]
fn short_completion_breaks_the_driver() {
    assert_eq!(broken_after(Mode::ShortUsed), Error::BadCompletion);
}

#[test]
fn foreign_descriptor_breaks_the_driver() {
    assert_eq!(broken_after(Mode::WrongId), Error::BadCompletion);
}

#[test]
fn hung_device_times_out() {
    assert_eq!(broken_after(Mode::Hang), Error::Timeout);
}
