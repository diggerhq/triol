#![cfg_attr(not(test), no_std)]

//! V01 boot screen: an original Tirol scene and a text mirror of the boot
//! console, drawn into a linear XRGB8888 framebuffer, plus the byte formats
//! needed to hand that framebuffer to QEMU's `ramfb` device through fw_cfg.
//!
//! Everything here is pure and host-tested. MMIO lives in `main.rs`.

use core::fmt;

mod font;
pub use font::{BOX, GLYPHS};

/// Screen geometry. The checker (`check.py`) keeps its own copy of these numbers.
pub const WIDTH: usize = 800;
pub const HEIGHT: usize = 600;
pub const BYTES_PER_PIXEL: usize = 4;
pub const FB_BYTES: usize = WIDTH * HEIGHT * BYTES_PER_PIXEL;

/// Palette, 0x00RRGGBB. Stored little-endian this is DRM XRGB8888.
pub const BG: u32 = 0x000E_1A2B;
pub const SUN: u32 = 0x00E8_A33D;
pub const PEAK_BACK: u32 = 0x0024_534A;
pub const PEAK_FRONT: u32 = 0x002F_6B5E;
pub const SNOW: u32 = 0x00F2_F5F7;
pub const PANEL: u32 = 0x0008_111C;
pub const TEXT: u32 = 0x009F_E3C1;

/// The wordmark: "TIROL" in the console font at 10x.
pub const MARK: &str = "TIROL";
pub const MARK_SCALE: usize = 10;
pub const MARK_X: usize = 255;
pub const MARK_Y: usize = 270;
/// Amber bar under the wordmark.
pub const BAR: Rect = Rect {
    x: 255,
    y: 352,
    w: 290,
    h: 6,
};
/// Mountains sit on this row.
pub const HORIZON: usize = 250;
/// (apex x, apex y, half base width, colour), drawn in order.
pub const PEAKS: [(usize, usize, usize, u32); 3] = [
    (470, 70, 190, PEAK_BACK),
    (330, 105, 150, PEAK_FRONT),
    (565, 125, 140, PEAK_FRONT),
];
pub const SUN_CENTER: (usize, usize) = (610, 105);
pub const SUN_RADIUS: usize = 30;

/// Console mirror panel and text grid.
pub const PANEL_RECT: Rect = Rect {
    x: 24,
    y: 380,
    w: 752,
    h: 204,
};
pub const TEXT_X: usize = 40;
pub const TEXT_Y: usize = 386;
pub const TEXT_SCALE: usize = 2;
pub const CELL_W: usize = 6 * TEXT_SCALE;
pub const CELL_H: usize = 9 * TEXT_SCALE;
pub const COLS: usize = 60;
pub const ROWS: usize = 11;
// The text grid fits inside the panel.
const _: () = assert!(TEXT_X + COLS * CELL_W <= PANEL_RECT.x + PANEL_RECT.w);
const _: () = assert!(TEXT_Y + ROWS * CELL_H <= PANEL_RECT.y + PANEL_RECT.h);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// Glyph rows for `c`. Lower case uses the upper-case glyph; anything else
/// without a glyph is a box.
pub fn glyph(c: u8) -> [u8; 7] {
    let c = c.to_ascii_uppercase();
    for (k, rows) in GLYPHS {
        if *k == c {
            return *rows;
        }
    }
    BOX
}

/// A linear 32-bit framebuffer. `stride` is in pixels. Writes outside
/// `width` x `height` are clipped.
pub struct Canvas<'a> {
    px: &'a mut [u32],
    width: usize,
    height: usize,
    stride: usize,
}

impl<'a> Canvas<'a> {
    /// `None` unless `px` holds `height` rows of `stride >= width` pixels.
    pub fn new(px: &'a mut [u32], width: usize, height: usize, stride: usize) -> Option<Self> {
        if stride < width || px.len() < stride.checked_mul(height)? {
            return None;
        }
        Some(Canvas {
            px,
            width,
            height,
            stride,
        })
    }

    pub fn put(&mut self, x: usize, y: usize, c: u32) {
        if x < self.width && y < self.height {
            self.px[y * self.stride + x] = c;
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Option<u32> {
        (x < self.width && y < self.height).then(|| self.px[y * self.stride + x])
    }

    pub fn fill(&mut self, r: Rect, c: u32) {
        let x1 = (r.x + r.w).min(self.width);
        let y1 = (r.y + r.h).min(self.height);
        for y in r.y.min(y1)..y1 {
            let row = y * self.stride;
            self.px[row + r.x.min(x1)..row + x1].fill(c);
        }
    }

    /// One glyph; each font cell becomes a `scale` x `scale` block.
    pub fn glyph(&mut self, x: usize, y: usize, scale: usize, ch: u8, c: u32) {
        for (gy, bits) in glyph(ch).iter().enumerate() {
            for gx in 0..5 {
                if bits & (0x10 >> gx) != 0 {
                    let r = Rect {
                        x: x + gx * scale,
                        y: y + gy * scale,
                        w: scale,
                        h: scale,
                    };
                    self.fill(r, c);
                }
            }
        }
    }

    /// A string on one line, advancing 6 cells per character.
    pub fn text(&mut self, x: usize, y: usize, scale: usize, s: &str, c: u32) {
        for (i, b) in s.bytes().enumerate() {
            self.glyph(x + i * 6 * scale, y, scale, b, c);
        }
    }
}

/// Triangle wave, 0..=amp..0 over `period` pixels: the jagged snow line.
fn zig(x: usize, period: usize, amp: usize) -> usize {
    let p = x % period;
    let half = period / 2;
    let d = if p < half { p } else { period - p };
    d * amp / half
}

/// Background, sun, mountains with snow caps, the wordmark, its bar and the
/// empty console panel. Original artwork for Tirol (an Alpine range).
pub fn draw_scene(cv: &mut Canvas<'_>) {
    let (w, h) = (cv.width, cv.height);
    cv.fill(Rect { x: 0, y: 0, w, h }, BG);

    let (sx, sy) = SUN_CENTER;
    let r2 = (SUN_RADIUS * SUN_RADIUS) as isize;
    for y in sy - SUN_RADIUS..=sy + SUN_RADIUS {
        for x in sx - SUN_RADIUS..=sx + SUN_RADIUS {
            let (dx, dy) = (x as isize - sx as isize, y as isize - sy as isize);
            if dx * dx + dy * dy <= r2 {
                cv.put(x, y, SUN);
            }
        }
    }

    for (ax, ay, half, colour) in PEAKS {
        let height = HORIZON - ay;
        for y in ay..HORIZON {
            // Half-width grows linearly from 0 at the apex to `half` at the base.
            let hw = (y - ay) * half / height;
            let snow_line = ay + height * 3 / 10;
            for x in ax - hw..=ax + hw {
                let snowy = y < snow_line + zig(x, 24, 8);
                cv.put(x, y, if snowy { SNOW } else { colour });
            }
        }
    }
    // A thin ridge line under the range.
    cv.fill(
        Rect {
            x: 0,
            y: HORIZON,
            w,
            h: 2,
        },
        PEAK_FRONT,
    );

    cv.text(MARK_X, MARK_Y, MARK_SCALE, MARK, SNOW);
    cv.fill(BAR, SUN);
    cv.fill(PANEL_RECT, PANEL);
}

/// The console mirror: a fixed text grid inside the panel. Long lines wrap;
/// output after the last row is dropped (no scrolling in v0).
pub struct Screen<'a> {
    pub canvas: Canvas<'a>,
    col: usize,
    row: usize,
}

impl<'a> Screen<'a> {
    pub fn new(canvas: Canvas<'a>) -> Self {
        Screen {
            canvas,
            col: 0,
            row: 0,
        }
    }

    pub fn byte(&mut self, b: u8) {
        match b {
            b'\n' => {
                self.col = 0;
                self.row += 1;
            }
            b'\r' => self.col = 0,
            _ => {
                if self.col == COLS {
                    self.col = 0;
                    self.row += 1;
                }
                if self.row < ROWS {
                    let x = TEXT_X + self.col * CELL_W;
                    let y = TEXT_Y + self.row * CELL_H;
                    self.canvas.glyph(x, y, TEXT_SCALE, b, TEXT);
                }
                self.col += 1;
            }
        }
    }
}

impl fmt::Write for Screen<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        s.bytes().for_each(|b| self.byte(b));
        Ok(())
    }
}

/// Bounded record of console output written before the display exists, so
/// the first boot lines can be replayed onto the screen. Overflow is dropped
/// and reported by `overflowed`.
pub struct History {
    buf: [u8; 1024],
    len: usize,
    lost: bool,
}

impl Default for History {
    fn default() -> Self {
        History {
            buf: [0; 1024],
            len: 0,
            lost: false,
        }
    }
}

impl History {
    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
    pub fn overflowed(&self) -> bool {
        self.lost
    }
}

impl fmt::Write for History {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            if self.len == self.buf.len() {
                self.lost = true;
                break;
            }
            self.buf[self.len] = b;
            self.len += 1;
        }
        Ok(())
    }
}

/// E07 rung-1 binding: the v0 T0 block that echoes the 16 challenge bytes
/// the runner loaded into A01's input page, as one launch with status 0
/// (`qa/demos/expect/boot-screen-proposed.json`). It comes after `TIROL READY`
/// because A08 rejects untyped lines after `T0 BOOT` and anything after `T0 END`.
pub fn write_challenge(challenge: &[u8; 16], out: &mut impl fmt::Write) -> fmt::Result {
    out.write_str("T0 BOOT 14\nT0 START 1\nT0 DATA 1 1 ")?;
    for byte in challenge {
        write!(out, "{byte:02x}")?;
    }
    out.write_str("\nT0 EXIT 1 0\nT0 END\n")
}

/// fw_cfg items and DMA control bits (QEMU docs/specs/fw_cfg.rst).
pub const FW_CFG_SIGNATURE: u16 = 0x0000;
pub const FW_CFG_ID: u16 = 0x0001;
pub const FW_CFG_FILE_DIR: u16 = 0x0019;
pub const FW_CFG_ID_DMA: u32 = 1 << 1;
pub const DMA_ERROR: u32 = 0x01;
pub const DMA_SELECT: u32 = 0x08;
pub const DMA_WRITE: u32 = 0x10;

/// DRM fourcc 'XR24': 32-bit x:R:G:B little-endian.
pub const XRGB8888: u32 = 0x3432_5258;
pub const RAMFB_FILE: &[u8] = b"etc/ramfb";

/// Control word of a DMA access that selects `key` and writes to it.
pub fn dma_write_control(key: u16) -> u32 {
    (u32::from(key) << 16) | DMA_SELECT | DMA_WRITE
}

/// The 28-byte big-endian `RAMFBCfg`: address, fourcc, flags, width, height, stride.
pub fn ramfb_config(addr: u64, width: u32, height: u32, stride_bytes: u32) -> [u8; 28] {
    let mut c = [0u8; 28];
    c[0..8].copy_from_slice(&addr.to_be_bytes());
    c[8..12].copy_from_slice(&XRGB8888.to_be_bytes());
    c[12..16].copy_from_slice(&0u32.to_be_bytes());
    c[16..20].copy_from_slice(&width.to_be_bytes());
    c[20..24].copy_from_slice(&height.to_be_bytes());
    c[24..28].copy_from_slice(&stride_bytes.to_be_bytes());
    c
}

/// Upper bound on directory entries scanned; QEMU virt has a few dozen.
pub const MAX_FILES: u32 = 4096;

/// Scan an fw_cfg file directory read byte-by-byte through `next`: a
/// big-endian u32 count, then 64-byte entries (be32 size, be16 select,
/// u16 reserved, 56-byte NUL-padded name). Returns (select, size).
pub fn find_file(mut next: impl FnMut() -> u8, name: &[u8]) -> Option<(u16, u32)> {
    if name.is_empty() || name.len() >= 56 {
        return None;
    }
    let mut take = |out: &mut [u8]| out.iter_mut().for_each(|b| *b = next());
    let mut n = [0u8; 4];
    take(&mut n);
    let count = u32::from_be_bytes(n);
    if count > MAX_FILES {
        return None;
    }
    for _ in 0..count {
        let mut e = [0u8; 64];
        take(&mut e);
        let size = u32::from_be_bytes([e[0], e[1], e[2], e[3]]);
        let select = u16::from_be_bytes([e[4], e[5]]);
        let field = &e[8..];
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        if &field[..end] == name {
            return Some((select, size));
        }
    }
    None
}

#[cfg(test)]
mod tests;
