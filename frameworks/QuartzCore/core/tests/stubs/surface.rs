//! STUB of the X01 compositor surface (`desktop/compositor/`, PR #68, not on main):
//! an XRGB8888 buffer (bytes B, G, R, X) that records every present.

use tirol_quartzcore::backend::{IRect, Surface};

pub struct StubSurface {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub presents: Vec<IRect>,
}

impl StubSurface {
    pub fn new(width: u32, height: u32) -> Self {
        StubSurface {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
            presents: Vec::new(),
        }
    }

    /// Binary PPM (P6) of the current buffer.
    #[allow(dead_code)] // used by tests/scene.rs only
    pub fn ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        for px in self.pixels.chunks(4) {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out
    }
}

impl Surface for StubSurface {
    fn width(&self) -> u32 {
        self.width
    }
    fn height(&self) -> u32 {
        self.height
    }
    fn stride(&self) -> usize {
        self.width as usize * 4
    }
    fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }
    fn present(&mut self, damage: IRect) {
        self.presents.push(damage);
    }
}
