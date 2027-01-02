//! The virtio-gpu driver: one polled split control queue, one request in flight.
//!
//! Error model (same shape as F09): the response type is checked against the one the command
//! expects, a device error type is returned as [`Error::Device`] and leaves the driver usable.
//! A timeout, a used-ring entry for a descriptor we did not post, a short used length or
//! DEVICE_NEEDS_RESET marks the driver broken: every later call returns [`Error::Broken`].
use crate::proto::{self as p, MemEntry, Pmode, Rect, WireError};
use crate::transport::{self as t, Transport};

/// Descriptors in the control queue. Each command uses two (request, response).
pub const QSIZE: u16 = 8;
/// Largest request or response the driver exchanges.
pub const MSG_MAX: usize = 4096;
/// Capability sets the driver records.
pub const MAX_CAPSETS: usize = 8;
const POLL_BOUND: u32 = 50_000_000;

const D_NEXT: u16 = 1;
const D_WRITE: u16 = 2;

/// Memory the device reads and writes. Guest physical = its address (identity map).
#[repr(C, align(4096))]
pub struct DmaArea {
    desc: [u8; 16 * QSIZE as usize],
    avail: [u8; 4 + 2 * QSIZE as usize + 2],
    _pad: [u8; 256 - 4 - 2 * QSIZE as usize - 2],
    used: [u8; 4 + 8 * QSIZE as usize + 2],
    _pad2: [u8; 4096 - 16 * QSIZE as usize - 256 - (4 + 8 * QSIZE as usize + 2)],
    req: [u8; MSG_MAX],
    resp: [u8; MSG_MAX],
}

impl DmaArea {
    pub const fn new() -> Self {
        Self {
            desc: [0; 16 * QSIZE as usize],
            avail: [0; 4 + 2 * QSIZE as usize + 2],
            _pad: [0; 256 - 4 - 2 * QSIZE as usize - 2],
            used: [0; 4 + 8 * QSIZE as usize + 2],
            _pad2: [0; 4096 - 16 * QSIZE as usize - 256 - (4 + 8 * QSIZE as usize + 2)],
            req: [0; MSG_MAX],
            resp: [0; MSG_MAX],
        }
    }
}

impl Default for DmaArea {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The device lacks VERSION_1 or refused FEATURES_OK.
    Features(u64),
    Transport(t::TransportError),
    Wire(WireError),
    /// The device answered with this error response type.
    Device(u32),
    /// The device answered with a response type the command does not produce.
    Unexpected(u32),
    Timeout,
    /// A used-ring entry is for a descriptor not in flight or shorter than the response.
    BadCompletion,
    /// An earlier fatal error; reset the device.
    Broken,
    /// The stride is not `width * 4` (virtio-gpu 2D resources are packed).
    Stride {
        width: u32,
        stride: u32,
    },
    /// Backing memory smaller than the resource or a zero or overflowing size.
    Range,
    /// The host does not offer what this entry point needs. Callers report T0 UNSUPPORTED.
    Unsupported(&'static str),
}

impl From<WireError> for Error {
    fn from(e: WireError) -> Self {
        Error::Wire(e)
    }
}

/// A packed B8G8R8X8 surface description.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
}

impl Surface {
    /// Refuses a stride other than `width * 4`: the device computes it from the width, so any
    /// other stride shears the image on the host. The `wrong-stride` negative control skips
    /// this check.
    pub fn new(width: u32, height: u32, stride: u32) -> Result<Self, Error> {
        if width == 0 || height == 0 {
            return Err(Error::Range);
        }
        let packed = width.checked_mul(p::BYTES_PER_PIXEL).ok_or(Error::Range)?;
        if stride < packed {
            return Err(Error::Stride { width, stride });
        }
        if !cfg!(feature = "wrong-stride") && stride != packed {
            return Err(Error::Stride { width, stride });
        }
        u64::from(stride)
            .checked_mul(u64::from(height))
            .ok_or(Error::Range)?;
        Ok(Self {
            width,
            height,
            stride,
        })
    }
    pub fn bytes(&self) -> u64 {
        u64::from(self.stride) * u64::from(self.height)
    }
    pub fn rect(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.width,
            h: self.height,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capset {
    pub id: u32,
    pub max_version: u32,
    pub max_size: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub commands: u32,
    pub device_errors: u32,
}

pub struct Gpu<T: Transport> {
    t: T,
    dma: *mut DmaArea,
    dma_pa: u64,
    avail_idx: u16,
    used_idx: u16,
    broken: bool,
    pub features: u64,
    pub num_scanouts: u32,
    pub capsets: [Capset; MAX_CAPSETS],
    pub num_capsets: usize,
    pub stats: Stats,
    resp: [u8; MSG_MAX],
    resp_len: usize,
}

/// Raw byte pointer to a field of the DMA area. Accesses through it are volatile.
macro_rules! dma_field {
    ($dma:expr, $f:ident) => {
        // SAFETY: `init`'s contract: the area is valid for the driver's life.
        unsafe { core::ptr::addr_of_mut!((*$dma).$f) }.cast::<u8>()
    };
}

impl<T: Transport> Gpu<T> {
    /// Resets and initialises the device, negotiating `VERSION_1` plus `want & offered`.
    ///
    /// # Safety
    /// `dma` must be valid, exclusively owned by this driver for its life, and visible to the
    /// device at guest physical address `dma_pa`.
    pub unsafe fn init(mut t: T, dma: *mut DmaArea, dma_pa: u64, want: u64) -> Result<Self, Error> {
        t.reset();
        t.set_status(t::S_ACKNOWLEDGE);
        t.set_status(t::S_ACKNOWLEDGE | t::S_DRIVER);
        let offered = t.device_features();
        if offered & p::F_VERSION_1 == 0 {
            t.set_status(t::S_FAILED);
            return Err(Error::Features(offered));
        }
        let features = p::F_VERSION_1 | (offered & want & 0x1f);
        t.set_driver_features(features);
        t.set_status(t::S_ACKNOWLEDGE | t::S_DRIVER | t::S_FEATURES_OK);
        if t.status() & t::S_FEATURES_OK == 0 {
            t.set_status(t::S_FAILED);
            return Err(Error::Features(offered));
        }
        // SAFETY: the caller's contract; zero the rings before the device sees them.
        unsafe { core::ptr::write_bytes(dma, 0, 1) };
        let desc = core::mem::offset_of!(DmaArea, desc) as u64;
        let avail = core::mem::offset_of!(DmaArea, avail) as u64;
        let used = core::mem::offset_of!(DmaArea, used) as u64;
        if let Err(e) = t.setup_queue(0, QSIZE, dma_pa + desc, dma_pa + avail, dma_pa + used) {
            t.set_status(t::S_FAILED);
            return Err(Error::Transport(e));
        }
        t.set_status(t::S_ACKNOWLEDGE | t::S_DRIVER | t::S_FEATURES_OK | t::S_DRIVER_OK);
        let num_scanouts = t.config32(8);
        let mut g = Self {
            t,
            dma,
            dma_pa,
            avail_idx: 0,
            used_idx: 0,
            broken: false,
            features,
            num_scanouts,
            capsets: [Capset::default(); MAX_CAPSETS],
            num_capsets: 0,
            stats: Stats::default(),
            resp: [0; MSG_MAX],
            resp_len: 0,
        };
        g.load_capsets()?;
        Ok(g)
    }

    pub fn has(&self, f: u64) -> bool {
        self.features & f != 0
    }

    pub fn transport(&mut self) -> &mut T {
        &mut self.t
    }

    /// Host-visible memory region for mappable blobs, if the transport exposes one.
    pub fn hostmem(&self) -> Option<(u64, u64)> {
        self.t.shm(1)
    }

    fn load_capsets(&mut self) -> Result<(), Error> {
        let n = self.t.config32(12) as usize;
        for i in 0..n.min(MAX_CAPSETS) {
            let len = p::get_capset_info(self.req(), i as u32)?;
            self.cmd(len, p::RESP_OK_CAPSET_INFO, p::HDR + 16)?;
            let (id, max_version, max_size) = p::parse_capset_info(&self.resp[..self.resp_len])?;
            self.capsets[self.num_capsets] = Capset {
                id,
                max_version,
                max_size,
            };
            self.num_capsets += 1;
        }
        Ok(())
    }

    pub fn capset(&self, id: u32) -> Option<Capset> {
        self.capsets[..self.num_capsets]
            .iter()
            .copied()
            .find(|c| c.id == id)
    }

    fn req(&mut self) -> &mut [u8] {
        // SAFETY: `init`'s contract; the device does not read `req` while no command is in
        // flight, and `cmd` is the only place that posts one.
        unsafe { &mut (*self.dma).req }
    }

    fn vw16(&mut self, field: *mut u8, at: usize, v: u16) {
        // SAFETY: `field` is inside the DMA area and `at + 2` within that field (callers).
        unsafe { core::ptr::write_volatile(field.add(at).cast::<[u8; 2]>(), v.to_le_bytes()) }
    }

    fn vr16(&self, field: *mut u8, at: usize) -> u16 {
        // SAFETY: as for `vw16`.
        u16::from_le_bytes(unsafe { core::ptr::read_volatile(field.add(at).cast::<[u8; 2]>()) })
    }

    fn vr32(&self, field: *mut u8, at: usize) -> u32 {
        // SAFETY: as for `vw16`.
        u32::from_le_bytes(unsafe { core::ptr::read_volatile(field.add(at).cast::<[u8; 4]>()) })
    }

    fn put_desc(&mut self, i: usize, addr: u64, len: u32, flags: u16, next: u16) {
        let d = dma_field!(self.dma, desc);
        let mut b = [0u8; 16];
        b[..8].copy_from_slice(&addr.to_le_bytes());
        b[8..12].copy_from_slice(&len.to_le_bytes());
        b[12..14].copy_from_slice(&flags.to_le_bytes());
        b[14..16].copy_from_slice(&next.to_le_bytes());
        // SAFETY: `i < QSIZE`, so 16 bytes at `i * 16` are inside `desc`.
        unsafe { core::ptr::write_volatile(d.add(i * 16).cast::<[u8; 16]>(), b) }
    }

    /// Posts the `len`-byte request in `req`, waits for the response and checks its type.
    /// On success the response is in `self.resp[..self.resp_len]`.
    fn cmd(&mut self, len: usize, expect: u32, min_len: usize) -> Result<(), Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        let dma = self.dma;
        let resp = dma_field!(dma, resp);
        // Poison the response so a short completion cannot read as stale success.
        // SAFETY: `resp` is MSG_MAX bytes inside the DMA area; no command is in flight.
        unsafe { core::ptr::write_bytes(resp, 0xa5, MSG_MAX) };
        let req_pa = self.dma_pa + core::mem::offset_of!(DmaArea, req) as u64;
        let resp_pa = self.dma_pa + core::mem::offset_of!(DmaArea, resp) as u64;
        self.put_desc(0, req_pa, len as u32, D_NEXT, 1);
        self.put_desc(1, resp_pa, MSG_MAX as u32, D_WRITE, 0);
        let avail = dma_field!(dma, avail);
        let slot = usize::from(self.avail_idx % QSIZE);
        self.vw16(avail, 4 + 2 * slot, 0);
        t::barrier();
        self.avail_idx = self.avail_idx.wrapping_add(1);
        self.vw16(avail, 2, self.avail_idx);
        self.t.notify(0);
        self.stats.commands += 1;
        let used = dma_field!(dma, used);
        let mut n = 0;
        while self.vr16(used, 2) == self.used_idx {
            n += 1;
            if n >= POLL_BOUND || self.t.status() & t::S_NEEDS_RESET != 0 {
                self.broken = true;
                return Err(Error::Timeout);
            }
            core::hint::spin_loop();
        }
        t::barrier();
        let e = usize::from(self.used_idx % QSIZE);
        let id = self.vr32(used, 4 + 8 * e);
        let got = self.vr32(used, 4 + 8 * e + 4) as usize;
        self.used_idx = self.used_idx.wrapping_add(1);
        if id != 0 || !(p::HDR..=MSG_MAX).contains(&got) {
            self.broken = true;
            return Err(Error::BadCompletion);
        }
        for (i, b) in self.resp[..got].iter_mut().enumerate() {
            // SAFETY: `got <= MSG_MAX` bytes inside `resp`.
            *b = unsafe { core::ptr::read_volatile(resp.add(i)) };
        }
        self.resp_len = got;
        let ty = p::resp_type(&self.resp[..got])?;
        if ty == expect {
            if got < min_len {
                self.broken = true;
                return Err(Error::BadCompletion);
            }
            return Ok(());
        }
        if (p::RESP_ERR_UNSPEC..=p::RESP_ERR_INVALID_PARAMETER).contains(&ty) {
            self.stats.device_errors += 1;
            return Err(Error::Device(ty));
        }
        Err(Error::Unexpected(ty))
    }

    fn nodata(&mut self, len: usize) -> Result<(), Error> {
        self.cmd(len, p::RESP_OK_NODATA, p::HDR)
    }

    pub fn display_info(&mut self) -> Result<[Pmode; p::MAX_SCANOUTS], Error> {
        let len = p::get_display_info(self.req())?;
        self.cmd(len, p::RESP_OK_DISPLAY_INFO, p::DISPLAY_INFO_LEN)?;
        Ok(p::parse_display_info(&self.resp[..self.resp_len])?)
    }

    pub fn create_2d(&mut self, id: u32, s: &Surface) -> Result<(), Error> {
        let len = p::resource_create_2d(self.req(), id, p::FORMAT_B8G8R8X8, s.width, s.height)?;
        self.nodata(len)
    }

    /// Attaches `mem` as the backing of resource `id`; it must cover `need` bytes.
    pub fn attach_backing(&mut self, id: u32, mem: &[MemEntry], need: u64) -> Result<(), Error> {
        let total: u64 = mem.iter().map(|m| u64::from(m.len)).sum();
        if mem.is_empty() || total < need {
            return Err(Error::Range);
        }
        let len = p::attach_backing(self.req(), id, mem)?;
        self.nodata(len)
    }

    pub fn set_scanout(&mut self, scanout: u32, id: u32, r: Rect) -> Result<(), Error> {
        if scanout >= self.num_scanouts {
            return Err(Error::Range);
        }
        let len = p::set_scanout(self.req(), scanout, id, r)?;
        self.nodata(len)
    }

    pub fn transfer_to_host_2d(&mut self, id: u32, r: Rect, offset: u64) -> Result<(), Error> {
        let len = p::transfer_to_host_2d(self.req(), id, r, offset)?;
        self.nodata(len)
    }

    pub fn flush(&mut self, id: u32, r: Rect) -> Result<(), Error> {
        let len = p::resource_flush(self.req(), id, r)?;
        self.nodata(len)
    }

    pub fn unref(&mut self, id: u32) -> Result<(), Error> {
        let len = p::resource_unref(self.req(), id)?;
        self.nodata(len)
    }

    /// Creates resource `id` over `backing`, shows it on `scanout` and pushes its pixels.
    pub fn scanout_2d(
        &mut self,
        scanout: u32,
        id: u32,
        s: &Surface,
        backing: MemEntry,
    ) -> Result<(), Error> {
        self.create_2d(id, s)?;
        self.attach_backing(id, &[backing], s.bytes())?;
        self.set_scanout(scanout, id, s.rect())?;
        self.transfer_to_host_2d(id, s.rect(), 0)?;
        self.flush(id, s.rect())
    }

    /// Copies capset `id` at `version` into `out`, returning its length.
    pub fn get_capset(&mut self, id: u32, version: u32, out: &mut [u8]) -> Result<usize, Error> {
        let c = self.capset(id).ok_or(Error::Unsupported("capset"))?;
        let len = p::get_capset(self.req(), id, version)?;
        self.cmd(len, p::RESP_OK_CAPSET, p::HDR)?;
        let n = (self.resp_len - p::HDR)
            .min(c.max_size as usize)
            .min(out.len());
        out[..n].copy_from_slice(&self.resp[p::HDR..p::HDR + n]);
        Ok(n)
    }

    /// Creates a context bound to `capset`. Refused locally (T0 UNSUPPORTED) if the device
    /// lacks CONTEXT_INIT or does not advertise the capset.
    pub fn ctx_create(&mut self, ctx_id: u32, capset: u32, name: &[u8]) -> Result<(), Error> {
        if !self.has(p::F_CONTEXT_INIT) || self.capset(capset).is_none() {
            return Err(Error::Unsupported(match capset {
                p::CAPSET_VENUS => "venus",
                p::CAPSET_CROSS_DOMAIN => "cross-domain",
                _ => "capset",
            }));
        }
        self.ctx_create_unchecked(ctx_id, capset, name)
    }

    /// `ctx_create` without the local capset check, so the host's own validation is visible.
    pub fn ctx_create_unchecked(
        &mut self,
        ctx_id: u32,
        capset: u32,
        name: &[u8],
    ) -> Result<(), Error> {
        if ctx_id == 0 {
            return Err(Error::Range);
        }
        let len = p::ctx_create(self.req(), ctx_id, capset, name)?;
        self.nodata(len)
    }

    /// Submit trusted kernel-generated words for an existing context. Success means
    /// the queue acknowledged the request, not that the renderer finished the work.
    pub fn submit_3d(&mut self, ctx_id: u32, stream: &[u8]) -> Result<(), Error> {
        if !self.has(p::F_VIRGL) {
            return Err(Error::Unsupported("submit-3d"));
        }
        let len = p::submit_3d(self.req(), ctx_id, stream)?;
        self.nodata(len)
    }

    pub fn ctx_destroy(&mut self, ctx_id: u32) -> Result<(), Error> {
        let len = p::ctx_destroy(self.req(), ctx_id)?;
        self.nodata(len)
    }

    pub fn ctx_attach(&mut self, ctx_id: u32, id: u32) -> Result<(), Error> {
        let len = p::ctx_resource(self.req(), true, ctx_id, id)?;
        self.nodata(len)
    }

    /// A blob resource over guest memory (BLOB_MEM_GUEST).
    pub fn create_guest_blob(
        &mut self,
        ctx_id: u32,
        id: u32,
        mem: &[MemEntry],
        size: u64,
    ) -> Result<(), Error> {
        if !self.has(p::F_RESOURCE_BLOB) {
            return Err(Error::Unsupported("resource-blob"));
        }
        let total: u64 = mem.iter().map(|m| u64::from(m.len)).sum();
        if size == 0 || size % 4096 != 0 || total < size {
            return Err(Error::Range);
        }
        let len = p::resource_create_blob(
            self.req(),
            ctx_id,
            id,
            p::BLOB_MEM_GUEST,
            p::BLOB_FLAG_SHAREABLE,
            0,
            size,
            mem,
        )?;
        self.nodata(len)
    }

    /// A host-allocated, mappable blob (BLOB_MEM_HOST3D) named by a context's `blob_id`.
    pub fn create_host_blob(
        &mut self,
        ctx_id: u32,
        id: u32,
        blob_id: u64,
        size: u64,
    ) -> Result<(), Error> {
        if !self.has(p::F_RESOURCE_BLOB) {
            return Err(Error::Unsupported("resource-blob"));
        }
        if self.hostmem().is_none() {
            return Err(Error::Unsupported("hostmem"));
        }
        let len = p::resource_create_blob(
            self.req(),
            ctx_id,
            id,
            p::BLOB_MEM_HOST3D,
            p::BLOB_FLAG_MAPPABLE,
            blob_id,
            size,
            &[],
        )?;
        self.nodata(len)
    }

    /// Maps blob `id` at `offset` of the host-visible region; returns its guest physical
    /// address and the map_info caching field.
    pub fn map_blob(&mut self, id: u32, offset: u64) -> Result<(u64, u32), Error> {
        let (base, size) = self.hostmem().ok_or(Error::Unsupported("hostmem"))?;
        if offset >= size || offset % 4096 != 0 {
            return Err(Error::Range);
        }
        let len = p::resource_map_blob(self.req(), id, offset)?;
        self.cmd(len, p::RESP_OK_MAP_INFO, p::HDR + 8)?;
        let info = p::parse_map_info(&self.resp[..self.resp_len])?;
        Ok((base + offset, info))
    }
}
