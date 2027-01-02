//! virtio-gpu control-queue wire format (virtio 1.2, section 5.7), encoded field by field.
//!
//! Requests are written into byte buffers with explicit little-endian fields and responses are
//! parsed the same way; nothing is cast to a host-native struct (contracts v0).

/// Bytes in `virtio_gpu_ctrl_hdr`: type, flags, fence_id, ctx_id, ring_idx, padding[3].
pub const HDR: usize = 24;

// Commands, 2D.
pub const CMD_GET_DISPLAY_INFO: u32 = 0x0100;
pub const CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
pub const CMD_RESOURCE_UNREF: u32 = 0x0102;
pub const CMD_SET_SCANOUT: u32 = 0x0103;
pub const CMD_RESOURCE_FLUSH: u32 = 0x0104;
pub const CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
pub const CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;
pub const CMD_RESOURCE_DETACH_BACKING: u32 = 0x0107;
pub const CMD_GET_CAPSET_INFO: u32 = 0x0108;
pub const CMD_GET_CAPSET: u32 = 0x0109;
pub const CMD_RESOURCE_CREATE_BLOB: u32 = 0x010c;
// Commands, 3D.
pub const CMD_CTX_CREATE: u32 = 0x0200;
pub const CMD_CTX_DESTROY: u32 = 0x0201;
pub const CMD_CTX_ATTACH_RESOURCE: u32 = 0x0202;
pub const CMD_CTX_DETACH_RESOURCE: u32 = 0x0203;
pub const CMD_SUBMIT_3D: u32 = 0x0207;
pub const CMD_RESOURCE_MAP_BLOB: u32 = 0x0208;

// Responses.
pub const RESP_OK_NODATA: u32 = 0x1100;
pub const RESP_OK_DISPLAY_INFO: u32 = 0x1101;
pub const RESP_OK_CAPSET_INFO: u32 = 0x1102;
pub const RESP_OK_CAPSET: u32 = 0x1103;
pub const RESP_OK_MAP_INFO: u32 = 0x1106;
pub const RESP_ERR_UNSPEC: u32 = 0x1200;
pub const RESP_ERR_OUT_OF_MEMORY: u32 = 0x1201;
pub const RESP_ERR_INVALID_SCANOUT_ID: u32 = 0x1202;
pub const RESP_ERR_INVALID_RESOURCE_ID: u32 = 0x1203;
pub const RESP_ERR_INVALID_CONTEXT_ID: u32 = 0x1204;
pub const RESP_ERR_INVALID_PARAMETER: u32 = 0x1205;

// Feature bits.
pub const F_VIRGL: u64 = 1 << 0;
pub const F_EDID: u64 = 1 << 1;
pub const F_RESOURCE_UUID: u64 = 1 << 2;
pub const F_RESOURCE_BLOB: u64 = 1 << 3;
pub const F_CONTEXT_INIT: u64 = 1 << 4;
pub const F_VERSION_1: u64 = 1 << 32;

// Capability sets.
pub const CAPSET_VIRGL: u32 = 1;
pub const CAPSET_VIRGL2: u32 = 2;
pub const CAPSET_GFXSTREAM_VULKAN: u32 = 3;
pub const CAPSET_VENUS: u32 = 4;
pub const CAPSET_CROSS_DOMAIN: u32 = 5;
pub const CAPSET_DRM: u32 = 6;

// Blob memory kinds and flags.
pub const BLOB_MEM_GUEST: u32 = 1;
pub const BLOB_MEM_HOST3D: u32 = 2;
pub const BLOB_MEM_HOST3D_GUEST: u32 = 3;
pub const BLOB_FLAG_MAPPABLE: u32 = 1;
pub const BLOB_FLAG_SHAREABLE: u32 = 2;

/// `VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM`: bytes B, G, R, X in memory.
pub const FORMAT_B8G8R8X8: u32 = 2;
/// The only pixel size this driver scans out.
pub const BYTES_PER_PIXEL: u32 = 4;

/// Scanouts the device may report.
pub const MAX_SCANOUTS: usize = 16;
/// Bytes in a `RESP_OK_DISPLAY_INFO` response.
pub const DISPLAY_INFO_LEN: usize = HDR + MAX_SCANOUTS * 24;
/// Bytes in the `debug_name` field of `CTX_CREATE`.
pub const CTX_NAME_LEN: usize = 64;

/// A rectangle in scanout pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// One guest memory span handed to the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemEntry {
    pub addr: u64,
    pub len: u32,
}

/// Encoding or decoding errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    /// The output buffer is too small for the request.
    Space,
    /// The response is shorter than its type requires.
    Short,
    /// A field is out of range (for example a name longer than 64 bytes).
    Range,
}

/// Little-endian writer over a fixed buffer.
pub struct Enc<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> Enc<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    pub fn len(&self) -> usize {
        self.pos
    }
    pub fn is_empty(&self) -> bool {
        self.pos == 0
    }
    fn put(&mut self, b: &[u8]) -> Result<(), WireError> {
        let end = self.pos.checked_add(b.len()).ok_or(WireError::Space)?;
        self.buf
            .get_mut(self.pos..end)
            .ok_or(WireError::Space)?
            .copy_from_slice(b);
        self.pos = end;
        Ok(())
    }
    pub fn u8(&mut self, v: u8) -> Result<(), WireError> {
        self.put(&[v])
    }
    pub fn u32(&mut self, v: u32) -> Result<(), WireError> {
        self.put(&v.to_le_bytes())
    }
    pub fn u64(&mut self, v: u64) -> Result<(), WireError> {
        self.put(&v.to_le_bytes())
    }
    pub fn bytes(&mut self, b: &[u8]) -> Result<(), WireError> {
        self.put(b)
    }
    pub fn rect(&mut self, r: Rect) -> Result<(), WireError> {
        self.u32(r.x)?;
        self.u32(r.y)?;
        self.u32(r.w)?;
        self.u32(r.h)
    }
    /// `virtio_gpu_ctrl_hdr` with no fence and ring 0.
    pub fn hdr(&mut self, ty: u32, ctx_id: u32) -> Result<(), WireError> {
        self.u32(ty)?;
        self.u32(0)?;
        self.u64(0)?;
        self.u32(ctx_id)?;
        self.put(&[0; 4])
    }
}

/// Reads a little-endian u32 at `off`, or `Short`.
pub fn le32(b: &[u8], off: usize) -> Result<u32, WireError> {
    let s = b.get(off..off.checked_add(4).ok_or(WireError::Short)?);
    let s = s.ok_or(WireError::Short)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Response type of a control response.
pub fn resp_type(b: &[u8]) -> Result<u32, WireError> {
    if b.len() < HDR {
        return Err(WireError::Short);
    }
    le32(b, 0)
}

pub fn get_display_info(out: &mut [u8]) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_GET_DISPLAY_INFO, 0)?;
    Ok(e.len())
}

pub fn resource_create_2d(
    out: &mut [u8],
    id: u32,
    format: u32,
    w: u32,
    h: u32,
) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_RESOURCE_CREATE_2D, 0)?;
    e.u32(id)?;
    e.u32(format)?;
    e.u32(w)?;
    e.u32(h)?;
    Ok(e.len())
}

pub fn resource_unref(out: &mut [u8], id: u32) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_RESOURCE_UNREF, 0)?;
    e.u32(id)?;
    e.u32(0)?;
    Ok(e.len())
}

pub fn attach_backing(out: &mut [u8], id: u32, mem: &[MemEntry]) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_RESOURCE_ATTACH_BACKING, 0)?;
    e.u32(id)?;
    e.u32(u32::try_from(mem.len()).map_err(|_| WireError::Range)?)?;
    for m in mem {
        e.u64(m.addr)?;
        e.u32(m.len)?;
        e.u32(0)?;
    }
    Ok(e.len())
}

pub fn detach_backing(out: &mut [u8], id: u32) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_RESOURCE_DETACH_BACKING, 0)?;
    e.u32(id)?;
    e.u32(0)?;
    Ok(e.len())
}

pub fn set_scanout(out: &mut [u8], scanout: u32, id: u32, r: Rect) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_SET_SCANOUT, 0)?;
    e.rect(r)?;
    e.u32(scanout)?;
    e.u32(id)?;
    Ok(e.len())
}

pub fn transfer_to_host_2d(
    out: &mut [u8],
    id: u32,
    r: Rect,
    offset: u64,
) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_TRANSFER_TO_HOST_2D, 0)?;
    e.rect(r)?;
    e.u64(offset)?;
    e.u32(id)?;
    e.u32(0)?;
    Ok(e.len())
}

pub fn resource_flush(out: &mut [u8], id: u32, r: Rect) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_RESOURCE_FLUSH, 0)?;
    e.rect(r)?;
    e.u32(id)?;
    e.u32(0)?;
    Ok(e.len())
}

pub fn get_capset_info(out: &mut [u8], index: u32) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_GET_CAPSET_INFO, 0)?;
    e.u32(index)?;
    e.u32(0)?;
    Ok(e.len())
}

pub fn get_capset(out: &mut [u8], id: u32, version: u32) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_GET_CAPSET, 0)?;
    e.u32(id)?;
    e.u32(version)?;
    Ok(e.len())
}

/// `CTX_CREATE` with `context_init` = capset id (low 8 bits), per VIRTIO_GPU_F_CONTEXT_INIT.
pub fn ctx_create(
    out: &mut [u8],
    ctx_id: u32,
    capset: u32,
    name: &[u8],
) -> Result<usize, WireError> {
    if name.len() > CTX_NAME_LEN || capset > 0xff {
        return Err(WireError::Range);
    }
    let mut e = Enc::new(out);
    e.hdr(CMD_CTX_CREATE, ctx_id)?;
    e.u32(name.len() as u32)?;
    e.u32(capset)?;
    let mut n = [0u8; CTX_NAME_LEN];
    n[..name.len()].copy_from_slice(name);
    e.bytes(&n)?;
    Ok(e.len())
}

/// Encode one complete stream of capset-specific words. The length field counts bytes.
pub fn submit_3d(out: &mut [u8], ctx_id: u32, stream: &[u8]) -> Result<usize, WireError> {
    if ctx_id == 0 || stream.is_empty() || stream.len() % 4 != 0 {
        return Err(WireError::Range);
    }
    let size = u32::try_from(stream.len()).map_err(|_| WireError::Range)?;
    let mut e = Enc::new(out);
    e.hdr(CMD_SUBMIT_3D, ctx_id)?;
    e.u32(size)?;
    e.u32(0)?;
    e.bytes(stream)?;
    Ok(e.len())
}

pub fn ctx_destroy(out: &mut [u8], ctx_id: u32) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_CTX_DESTROY, ctx_id)?;
    Ok(e.len())
}

pub fn ctx_resource(
    out: &mut [u8],
    attach: bool,
    ctx_id: u32,
    id: u32,
) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    let ty = if attach {
        CMD_CTX_ATTACH_RESOURCE
    } else {
        CMD_CTX_DETACH_RESOURCE
    };
    e.hdr(ty, ctx_id)?;
    e.u32(id)?;
    e.u32(0)?;
    Ok(e.len())
}

/// `RESOURCE_CREATE_BLOB` followed by its memory entries.
#[allow(clippy::too_many_arguments)]
pub fn resource_create_blob(
    out: &mut [u8],
    ctx_id: u32,
    id: u32,
    blob_mem: u32,
    flags: u32,
    blob_id: u64,
    size: u64,
    mem: &[MemEntry],
) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_RESOURCE_CREATE_BLOB, ctx_id)?;
    e.u32(id)?;
    e.u32(blob_mem)?;
    e.u32(flags)?;
    e.u32(u32::try_from(mem.len()).map_err(|_| WireError::Range)?)?;
    e.u64(blob_id)?;
    e.u64(size)?;
    for m in mem {
        e.u64(m.addr)?;
        e.u32(m.len)?;
        e.u32(0)?;
    }
    Ok(e.len())
}

pub fn resource_map_blob(out: &mut [u8], id: u32, offset: u64) -> Result<usize, WireError> {
    let mut e = Enc::new(out);
    e.hdr(CMD_RESOURCE_MAP_BLOB, 0)?;
    e.u32(id)?;
    e.u32(0)?;
    e.u64(offset)?;
    Ok(e.len())
}

/// One scanout from `RESP_OK_DISPLAY_INFO`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Pmode {
    pub r: Rect,
    pub enabled: bool,
}

pub fn parse_display_info(b: &[u8]) -> Result<[Pmode; MAX_SCANOUTS], WireError> {
    if b.len() < DISPLAY_INFO_LEN {
        return Err(WireError::Short);
    }
    let mut out = [Pmode::default(); MAX_SCANOUTS];
    for (i, m) in out.iter_mut().enumerate() {
        let o = HDR + i * 24;
        m.r = Rect {
            x: le32(b, o)?,
            y: le32(b, o + 4)?,
            w: le32(b, o + 8)?,
            h: le32(b, o + 12)?,
        };
        m.enabled = le32(b, o + 16)? != 0;
    }
    Ok(out)
}

/// `RESP_OK_CAPSET_INFO`: (capset_id, max_version, max_size).
pub fn parse_capset_info(b: &[u8]) -> Result<(u32, u32, u32), WireError> {
    if b.len() < HDR + 16 {
        return Err(WireError::Short);
    }
    Ok((le32(b, HDR)?, le32(b, HDR + 4)?, le32(b, HDR + 8)?))
}

/// `RESP_OK_MAP_INFO`: the map_info caching field.
pub fn parse_map_info(b: &[u8]) -> Result<u32, WireError> {
    if b.len() < HDR + 8 {
        return Err(WireError::Short);
    }
    le32(b, HDR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_layout() {
        let mut b = [0xffu8; 64];
        let n = ctx_destroy(&mut b, 7).unwrap();
        assert_eq!(n, HDR);
        assert_eq!(
            &b[..HDR],
            &[1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn request_sizes_match_the_spec() {
        let mut b = [0u8; 256];
        let r = Rect::default();
        assert_eq!(resource_create_2d(&mut b, 1, 2, 3, 4).unwrap(), 40);
        assert_eq!(set_scanout(&mut b, 0, 1, r).unwrap(), 48);
        assert_eq!(resource_flush(&mut b, 1, r).unwrap(), 48);
        assert_eq!(transfer_to_host_2d(&mut b, 1, r, 0).unwrap(), 56);
        assert_eq!(get_capset_info(&mut b, 0).unwrap(), 32);
        assert_eq!(get_capset(&mut b, 4, 0).unwrap(), 32);
        assert_eq!(ctx_create(&mut b, 1, CAPSET_VENUS, b"x").unwrap(), 96);
        assert_eq!(resource_map_blob(&mut b, 1, 0).unwrap(), 40);
        let m = [MemEntry {
            addr: 0x1000,
            len: 0x2000,
        }];
        assert_eq!(attach_backing(&mut b, 1, &m).unwrap(), 32 + 16);
        assert_eq!(
            resource_create_blob(&mut b, 0, 1, 1, 0, 0, 4096, &m).unwrap(),
            56 + 16
        );
    }

    #[test]
    fn ctx_create_carries_the_capset_in_context_init() {
        let mut b = [0u8; 96];
        ctx_create(&mut b, 3, CAPSET_VENUS, b"tirol").unwrap();
        assert_eq!(le32(&b, 16).unwrap(), 3);
        assert_eq!(le32(&b, HDR).unwrap(), 5);
        assert_eq!(le32(&b, HDR + 4).unwrap(), CAPSET_VENUS);
        assert_eq!(&b[HDR + 8..HDR + 13], b"tirol");
        assert!(b[HDR + 13..].iter().all(|&c| c == 0));
        assert_eq!(ctx_create(&mut b, 3, 256, b"x"), Err(WireError::Range));
        assert_eq!(ctx_create(&mut b, 3, 4, &[b'a'; 65]), Err(WireError::Range));
    }

    #[test]
    fn small_buffers_and_short_responses_are_refused() {
        let mut b = [0u8; 39];
        assert_eq!(
            resource_create_2d(&mut b, 1, 2, 3, 4),
            Err(WireError::Space)
        );
        assert_eq!(
            parse_display_info(&[0; DISPLAY_INFO_LEN - 1]),
            Err(WireError::Short)
        );
        assert_eq!(parse_capset_info(&[0; HDR + 15]), Err(WireError::Short));
        assert_eq!(resp_type(&[0; HDR - 1]), Err(WireError::Short));
    }
}
