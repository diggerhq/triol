//! Pixel formats and surface layout: planes, rows and allocation size.
//!
//! Tirol choices, to be checked against a Mac capture (README "Unverified"): rows are
//! aligned to [`ROW_ALIGN`] bytes, plane 1 starts at the next [`ROW_ALIGN`] boundary after
//! plane 0, and the allocation is rounded up to the 16 KiB page. A surface with one plane
//! reports a plane count of 0, as the public API does for non-planar surfaces.

use crate::abi::*;

pub const PAGE: u64 = 16 * 1024;
/// Row and plane alignment in bytes.
pub const ROW_ALIGN: u64 = 64;
/// Largest width or height accepted.
pub const MAX_DIM: u32 = 16384;
pub const MAX_PLANES: usize = 2;

/// One plane of a format: bytes per element and the subsampling shifts of the plane
/// against the surface's width and height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaneFmt {
    pub bpe: u32,
    pub hshift: u32,
    pub vshift: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub code: u32,
    pub planar: bool,
    pub planes: [PlaneFmt; MAX_PLANES],
}

const fn packed(code: u32, bpe: u32) -> Format {
    let p = PlaneFmt {
        bpe,
        hshift: 0,
        vshift: 0,
    };
    Format {
        code,
        planar: false,
        planes: [p, p],
    }
}

/// Bi-planar 4:2:0: full-size luma, half-size interleaved chroma.
const fn biplanar420(code: u32, luma: u32) -> Format {
    Format {
        code,
        planar: true,
        planes: [
            PlaneFmt {
                bpe: luma,
                hshift: 0,
                vshift: 0,
            },
            PlaneFmt {
                bpe: 2 * luma,
                hshift: 1,
                vshift: 1,
            },
        ],
    }
}

/// The formats CoreAnimation and Metal back layers and textures with.
pub const FORMATS: [Format; 11] = [
    packed(PF_BGRA, 4),
    packed(PF_RGBA, 4),
    packed(PF_L10R, 4),
    packed(PF_RGHA, 8),
    packed(PF_RGFA, 16),
    packed(PF_L008, 1),
    packed(PF_L016, 2),
    packed(PF_2C08, 2),
    biplanar420(PF_420V, 1),
    biplanar420(PF_420F, 1),
    biplanar420(PF_X420, 2),
];

pub fn format(code: u32) -> Option<&'static Format> {
    FORMATS.iter().find(|f| f.code == code)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Plane {
    pub width: u32,
    pub height: u32,
    pub bpe: u32,
    pub bpr: u64,
    /// Byte offset of the plane in the allocation.
    pub offset: u64,
    /// `bpr * height`.
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    /// 0 for a single-plane surface, else the number of planes.
    pub plane_count: u32,
    /// Plane 0 is the whole surface when `plane_count == 0`.
    pub planes: [Plane; MAX_PLANES],
    /// Page-rounded.
    pub alloc_size: u64,
}

/// Why a layout was refused: a bad argument, or a format Tirol does not implement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutErr {
    Bad,
    UnknownFormat,
    PlanarRowBytes,
}

fn align(x: u64, a: u64) -> Option<u64> {
    Some(x.checked_add(a - 1)? & !(a - 1))
}

impl Layout {
    /// `bpr` and `alloc` of 0 mean "choose"; a non-zero value must be at least what the
    /// layout needs. An explicit `bpr` is not accepted for planar formats.
    pub fn new(
        width: u32,
        height: u32,
        code: u32,
        bpr: u64,
        alloc: u64,
    ) -> Result<Layout, LayoutErr> {
        let f = format(code).ok_or(LayoutErr::UnknownFormat)?;
        if width == 0 || height == 0 || width > MAX_DIM || height > MAX_DIM {
            return Err(LayoutErr::Bad);
        }
        if f.planar && bpr != 0 {
            return Err(LayoutErr::PlanarRowBytes);
        }
        let n = if f.planar { MAX_PLANES } else { 1 };
        let mut planes = [Plane::default(); MAX_PLANES];
        let mut end = 0u64;
        for (i, pf) in f.planes[..n].iter().enumerate() {
            // Subsampled planes round up: a 5-pixel row has 3 chroma samples.
            let w = width.div_ceil(1 << pf.hshift);
            let h = height.div_ceil(1 << pf.vshift);
            let min = u64::from(w) * u64::from(pf.bpe);
            let row = if bpr == 0 {
                align(min, ROW_ALIGN).ok_or(LayoutErr::Bad)?
            } else if bpr < min || bpr % u64::from(pf.bpe) != 0 {
                return Err(LayoutErr::Bad);
            } else {
                bpr
            };
            let size = row.checked_mul(u64::from(h)).ok_or(LayoutErr::Bad)?;
            let offset = align(end, ROW_ALIGN).ok_or(LayoutErr::Bad)?;
            end = offset.checked_add(size).ok_or(LayoutErr::Bad)?;
            planes[i] = Plane {
                width: w,
                height: h,
                bpe: pf.bpe,
                bpr: row,
                offset,
                size,
            };
        }
        let need = align(end, PAGE).ok_or(LayoutErr::Bad)?;
        let alloc_size = match alloc {
            0 => need,
            a if a < end => return Err(LayoutErr::Bad),
            a => align(a, PAGE).ok_or(LayoutErr::Bad)?,
        };
        Ok(Layout {
            width,
            height,
            format: code,
            plane_count: if f.planar { n as u32 } else { 0 },
            planes,
            alloc_size,
        })
    }

    /// Plane `i`, where a single-plane surface answers for plane 0 only.
    pub fn plane(&self, i: u32) -> Option<&Plane> {
        let n = self.plane_count.max(1);
        (i < n).then(|| &self.planes[i as usize])
    }

    /// `SEL_GET` value for `key | plane << 8`; `None` for an unknown key or plane.
    pub fn get(&self, key: u32, seed: u32) -> Option<u64> {
        let plane = key >> KEY_PLANE_SHIFT;
        let k = key & ((1 << KEY_PLANE_SHIFT) - 1);
        let surface_wide = matches!(
            k,
            KEY_PIXEL_FORMAT | KEY_ALLOC_SIZE | KEY_PLANE_COUNT | KEY_SEED
        );
        if surface_wide {
            if plane != 0 {
                return None;
            }
            return Some(match k {
                KEY_PIXEL_FORMAT => u64::from(self.format),
                KEY_ALLOC_SIZE => self.alloc_size,
                KEY_PLANE_COUNT => u64::from(self.plane_count),
                _ => u64::from(seed),
            });
        }
        let p = self.plane(plane)?;
        // Plane-less queries of a planar surface describe plane 0's grid in surface
        // pixels: width and height are the surface's own.
        Some(match k {
            KEY_WIDTH if plane == 0 => u64::from(self.width),
            KEY_HEIGHT if plane == 0 => u64::from(self.height),
            KEY_WIDTH => u64::from(p.width),
            KEY_HEIGHT => u64::from(p.height),
            KEY_BYTES_PER_ELEMENT => u64::from(p.bpe),
            KEY_BYTES_PER_ROW => p.bpr,
            KEY_ELEMENT_WIDTH | KEY_ELEMENT_HEIGHT => 1,
            KEY_PLANE_OFFSET => p.offset,
            KEY_PLANE_SIZE => p.size,
            _ => return None,
        })
    }
}
