//! Single-connection X01 adapter for the C05 display tests.
//! An SCM_RIGHTS transfer captures the file contents at send time. This
//! supports immutable buffers, not subsequent writes to shared mappings.
extern crate alloc;

use alloc::{boxed::Box, vec, vec::Vec};
use tirol_compositor::fb::FrameBuffer;
use tirol_compositor::scene::Compositor;
use tirol_compositor::server::{ClientId, Memory, PoolMem, Server};
use tirol_compositor::wire::MAX_MESSAGE;

const WIDTH: usize = 800;
const HEIGHT: usize = 600;
const RIGHTS: usize = 8;
const MAX_POOL: usize = WIDTH * HEIGHT * 4;

struct Snapshots([Option<Vec<u8>>; RIGHTS]);

struct Pool {
    bytes: Vec<u8>,
    size: usize,
}

impl PoolMem for Pool {
    fn size(&self) -> usize {
        self.size
    }

    fn read(&self, offset: usize, out: &mut [u8]) -> bool {
        let Some(src) = self.bytes[..self.size]
            .get(offset..)
            .and_then(|b| b.get(..out.len()))
        else {
            return false;
        };
        out.copy_from_slice(src);
        true
    }

    fn resize(&mut self, size: usize) -> bool {
        if size < self.size || size > self.bytes.len() {
            return false;
        }
        self.size = size;
        true
    }
}

impl Memory for Snapshots {
    fn map(&mut self, fd: i32, size: usize) -> Option<Box<dyn PoolMem>> {
        let bytes = self.0.get_mut(fd as usize)?.take()?;
        if size > bytes.len() {
            return None;
        }
        Some(Box::new(Pool { bytes, size }))
    }

    fn close(&mut self, fd: i32) {
        if let Some(slot) = self.0.get_mut(fd as usize) {
            *slot = None;
        }
    }
}

pub struct Display {
    server: Server<Snapshots>,
    client: ClientId,
    input: Vec<u8>,
    pixels: Vec<u8>,
    mapped: bool,
    frame_ms: u32,
    #[cfg(feature = "repeat-display")]
    frames: u8,
}

impl Display {
    pub fn new() -> Self {
        let scene = Compositor::new(WIDTH as i32, HEIGHT as i32, 2, 0x1d2b36);
        let mut server = Server::new(scene, Snapshots([const { None }; RIGHTS]));
        let client = server.add_client();
        let mut display = Self {
            server,
            client,
            input: Vec::with_capacity(MAX_MESSAGE),
            pixels: vec![0; WIDTH * HEIGHT * 4],
            mapped: false,
            frame_ms: 0,
            #[cfg(feature = "repeat-display")]
            frames: 0,
        };
        display.render();
        display
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// True once the first mapped frame has been rendered.
    pub fn mapped(&self) -> bool {
        self.mapped
    }

    /// An error is terminal for this connection. X01 owns the ordered FD
    /// queue, so a right arriving with a partial request survives until map.
    pub fn feed(&mut self, mut bytes: &[u8], pools: Vec<Vec<u8>>) -> Result<Vec<u8>, ()> {
        if self.server.is_dead(self.client) {
            return Err(());
        }
        for snapshot in pools {
            if snapshot.len() > MAX_POOL {
                return Err(());
            }
            let slots = &mut self.server.memory().0;
            let fd = slots.iter().position(Option::is_none).ok_or(())?;
            slots[fd] = Some(snapshot);
            self.server.push_fd(self.client, fd as i32);
        }
        if bytes.is_empty() {
            return Ok(Vec::new());
        }
        while !bytes.is_empty() {
            let n = bytes.len().min(MAX_MESSAGE - self.input.len());
            self.input.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            self.server.dispatch(self.client, &mut self.input);
            if self.server.is_dead(self.client) || self.input.len() == MAX_MESSAGE {
                return Err(());
            }
        }
        self.server.take_log();
        self.render();
        Ok(self.server.take_output(self.client))
    }

    fn render(&mut self) {
        if self.server.wants_render() {
            let mut fb = FrameBuffer::new(
                &mut self.pixels,
                WIDTH as i32,
                HEIGHT as i32,
                (WIDTH * 4) as i32,
            );
            let _painted = self.server.render(&mut fb, self.frame_ms);
            self.frame_ms = self.frame_ms.wrapping_add(16);
            #[cfg(feature = "repeat-display")]
            if !_painted.is_empty() {
                // Neither background initialization nor callback-only renders
                // count. Observe the actual scene, not the client's object IDs.
                if let &[surface] = self.server.compositor.mapped_surfaces() {
                    self.mapped = true;
                    self.frames = self.frames.saturating_add(1);
                    crate::unix::report_frame(surface, &self.pixels);
                    if self.frames == 2 {
                        self.server.request_close_mapped(self.client);
                    }
                }
            }
            #[cfg(not(feature = "repeat-display"))]
            if !self.mapped {
                self.mapped = self.server.request_close_mapped(self.client) != 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tirol_compositor::wire::{next_message, Event};

    #[test]
    fn fragmented_pool_commit_and_close() {
        let mut d = Display::new();
        let mut requests = vec![];
        Event::new(1, 1).uint(2).write(&mut requests);
        for (global, iface, id) in [
            (1, "wl_compositor", 3),
            (2, "wl_shm", 4),
            (4, "xdg_wm_base", 5),
        ] {
            Event::new(2, 0)
                .uint(global)
                .string(iface)
                .uint(1)
                .uint(id)
                .write(&mut requests);
        }
        Event::new(3, 0).uint(6).write(&mut requests);
        Event::new(5, 2).uint(7).uint(6).write(&mut requests);
        Event::new(7, 1).uint(8).write(&mut requests);
        Event::new(6, 6).write(&mut requests);
        let events = d.feed(&requests, vec![]).unwrap();
        let mut rest = events.as_slice();
        let mut serial = None;
        while !rest.is_empty() {
            let (msg, n) = next_message(rest).unwrap();
            assert_ne!((msg.sender, msg.opcode), (8, 1));
            if (msg.sender, msg.opcode) == (7, 0) {
                serial = Some(u32::from_ne_bytes(msg.body.try_into().unwrap()));
            }
            rest = &rest[n..];
        }
        requests.clear();
        Event::new(7, 4).uint(serial.unwrap()).write(&mut requests);
        Event::new(4, 0).uint(9).int(4).write(&mut requests);
        Event::new(9, 0)
            .uint(10)
            .int(0)
            .int(1)
            .int(1)
            .int(4)
            .uint(1)
            .write(&mut requests);
        Event::new(9, 1).write(&mut requests);
        Event::new(6, 1).uint(10).int(0).int(0).write(&mut requests);
        Event::new(6, 2)
            .int(0)
            .int(0)
            .int(1)
            .int(1)
            .write(&mut requests);
        d.feed(&requests[..13], vec![vec![1, 2, 3, 0]]).unwrap();
        let before = d.feed(&requests[13..], vec![]).unwrap();
        assert!(!d.mapped());
        assert!(before.len() == 12 && next_message(&before).unwrap().0.sender == 1);
        let at = (48 * WIDTH + 64) * 4;
        assert_eq!(&d.pixels()[at..at + 3], &[0x36, 0x2b, 0x1d]);
        requests.clear();
        Event::new(6, 6).write(&mut requests);
        let after = d.feed(&requests, vec![]).unwrap();
        let mut expected = vec![];
        Event::new(10, 0).write(&mut expected); // wl_buffer.release
        Event::new(8, 1).write(&mut expected); // xdg_toplevel.close
        assert_eq!(after, expected);
        assert!(d.mapped());
        assert_eq!(&d.pixels()[at..at + 3], &[1, 2, 3]);
        assert!(d.feed(&requests, vec![]).unwrap().is_empty());
    }

    #[test]
    fn pending_rights_are_bounded() {
        let mut d = Display::new();
        assert!(d.feed(&[1], vec![vec![0]; RIGHTS]).unwrap().is_empty());
        assert!(d.feed(&[], vec![]).unwrap().is_empty());
        assert!(d.feed(&[0], vec![vec![0]]).is_err());
    }
}
