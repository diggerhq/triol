//! A software framebuffer in the V01 boot-screen layout: XRGB8888, little
//! endian (bytes B, G, R, X), `stride` bytes per row. On the host it is a
//! `Vec`; in the guest it is the ramfb (later virtio-gpu) scanout memory.

use crate::region::Rect;

pub struct FrameBuffer<'a> {
    data: &'a mut [u8],
    width: i32,
    height: i32,
    stride: i32,
}

impl<'a> FrameBuffer<'a> {
    /// Panics if the geometry does not fit `data` (a programming error, not input).
    pub fn new(data: &'a mut [u8], width: i32, height: i32, stride: i32) -> Self {
        assert!(width > 0 && height > 0 && stride >= width * 4);
        assert!(data.len() >= (stride as usize) * (height as usize - 1) + width as usize * 4);
        FrameBuffer {
            data,
            width,
            height,
            stride,
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }
    pub fn height(&self) -> i32 {
        self.height
    }
    pub fn stride(&self) -> i32 {
        self.stride
    }

    /// The `width * 4` visible bytes of row `y`.
    pub fn row_mut(&mut self, y: i32) -> &mut [u8] {
        let o = (y * self.stride) as usize;
        &mut self.data[o..o + self.width as usize * 4]
    }

    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        let o = (y * self.stride + x * 4) as usize;
        u32::from_le_bytes([
            self.data[o],
            self.data[o + 1],
            self.data[o + 2],
            self.data[o + 3],
        ])
    }

    pub fn fill(&mut self, r: Rect, color: u32) {
        let r = r.intersect(&Rect::new(0, 0, self.width, self.height));
        let c = color.to_le_bytes();
        for y in r.y..r.bottom() {
            let row = self.row_mut(y);
            for px in row[r.x as usize * 4..r.right() as usize * 4].chunks_exact_mut(4) {
                px.copy_from_slice(&c);
            }
        }
    }
}

/// Premultiplied source-over onto an opaque destination. Per channel:
/// `out = s + (d * (255 - a) + 127) / 255`; the result is opaque.
pub fn blend_over(src: u32, dst: u32) -> u32 {
    let a = src >> 24;
    if a == 255 {
        return src;
    }
    let mut out = 0xff00_0000;
    for sh in [0, 8, 16] {
        let s = (src >> sh) & 0xff;
        let d = (dst >> sh) & 0xff;
        let c = (s + (d * (255 - a) + 127) / 255).min(255);
        out |= c << sh;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_edges() {
        assert_eq!(blend_over(0xff123456, 0xff000000), 0xff123456);
        assert_eq!(blend_over(0x00000000, 0xff654321), 0xff654321);
        // 50% premultiplied red over white.
        assert_eq!(blend_over(0x80800000, 0xffffffff), 0xffff7f7f);
    }

    #[test]
    fn stride_is_respected() {
        let mut m = vec![0u8; 3 * 16];
        let mut fb = FrameBuffer::new(&mut m, 2, 3, 16);
        fb.fill(Rect::new(0, 0, 2, 3), 0x00aabbcc);
        assert_eq!(fb.pixel(1, 2), 0x00aabbcc);
        assert_eq!(&m[8..16], &[0u8; 8]);
    }
}
