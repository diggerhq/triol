//! Display-owned X03 overlay for a single CPU and one shared Wayland scene.
use super::{HEIGHT, WIDTH};
use alloc::{boxed::Box, vec, vec::Vec};
use tirol_bootscreen::Canvas;
use tirol_shell::{draw, launcher::Launcher, layout};

const N: usize = WIDTH * HEIGHT;
pub struct Service {
    state: Launcher,
    scene: Vec<u32>,
    frame: &'static mut [u32],
    ready: bool,
    generation: u32,
}

impl Service {
    pub fn new() -> Self {
        Self {
            state: Launcher::default(),
            scene: vec![0; N],
            // One display per boot. Keep the DMA target alive even if a
            // subsequent Wayland transport error drops the peer.
            frame: Box::leak(vec![0; N].into_boxed_slice()),
            ready: false,
            generation: 0,
        }
    }

    pub fn pixels(&self) -> &[u8] {
        // SAFETY: initialized u32 words have no padding, same borrow lifetime.
        unsafe { core::slice::from_raw_parts(self.frame.as_ptr().cast(), N * 4) }
    }

    pub fn compose(&mut self, pixels: &[u8]) {
        for (dst, src) in self.scene.iter_mut().zip(pixels.chunks_exact(4)) {
            *dst = u32::from_le_bytes(src.try_into().unwrap());
        }
        self.redraw();
    }

    fn redraw(&mut self) {
        self.frame.copy_from_slice(&self.scene);
        let mut cv = Canvas::new(self.frame, WIDTH, HEIGHT, WIDTH).unwrap();
        draw::overlay(self.state, &mut cv);
        if !self.ready {
            self.ready = crate::scanout::publish(self.pixels()) == Ok(true);
        }
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn control(&mut self, command: [u32; 3]) -> Result<[u32; 12], u32> {
        if !self.ready {
            return Err(6);
        }
        let mut next = self.state;
        let mut hit = 0;
        match command {
            [0, 0, 0] => {}
            [1, on @ 0..=1, 0] => {
                next.set_auto_hide(on != 0);
            }
            [op @ 2..=3, x, y] if x < WIDTH as u32 && y < HEIGHT as u32 => {
                let (x, y) = (x as usize, y as usize);
                if op == 2 {
                    next.motion(x, y);
                }
                hit = next.tile(x, y).map_or(0, |i| i as u32 + 1);
            }
            _ => return Err(22),
        }
        let work = next.work_area();
        let changed = next != self.state;
        // Only X03's left rail with the tile run at its start has a
        // verified mapping. Reject other placements instead of misreporting.
        let pinned = Launcher::Pinned.work_area();
        let first = layout::tile_rect(0);
        if pinned.x != layout::RAIL_W
            || pinned.x + pinned.w != WIDTH
            || first.x + first.w > pinned.x
            || first.y < pinned.y
            || first.y - pinned.y != layout::TILE_STEP - first.h
            || !Launcher::Pinned.captures(0, first.y)
        {
            return Err(78);
        }
        const LEFT: u32 = 3;
        const START: u32 = 1;
        let reply = [
            LEFT,
            START,
            next.auto_hide() as u32,
            next.visible() as u32,
            work.x as u32,
            work.y as u32,
            work.w as u32,
            work.h as u32,
            hit,
            self.generation.wrapping_add(changed as u32),
            WIDTH as u32,
            HEIGHT as u32,
        ];
        if changed {
            self.state = next;
            self.redraw();
        }
        Ok(reply)
    }
}
