//! STUB for B05 (PR #33, `worker/B05` at f425c834): the shape of `tirol_tasks::Handles`,
//! written here so F01 can pre-integrate without a path dependency on an unmerged crate.
//! Replaced by `tirol_tasks::{Handle, Handles, HANDLES}` once B05 merges; test-only, never
//! built into the library.

pub const HANDLES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Closed,
    Stdin,
    Stdout,
    Stderr,
    Test(u32),
}

pub struct Handles {
    slots: [Handle; HANDLES],
}

impl Handles {
    pub fn v0() -> Handles {
        let mut slots = [Handle::Closed; HANDLES];
        slots[0] = Handle::Stdin;
        slots[1] = Handle::Stdout;
        slots[2] = Handle::Stderr;
        Handles { slots }
    }
    pub fn get(&self, fd: i32) -> Handle {
        usize::try_from(fd)
            .ok()
            .and_then(|i| self.slots.get(i).copied())
            .unwrap_or(Handle::Closed)
    }
    pub fn open(&mut self, h: Handle) -> Option<i32> {
        if h == Handle::Closed {
            return None;
        }
        let i = self.slots.iter().position(|s| *s == Handle::Closed)?;
        self.slots[i] = h;
        Some(i as i32)
    }
    pub fn close(&mut self, fd: i32) -> bool {
        match usize::try_from(fd).ok().filter(|&i| i < HANDLES) {
            Some(i) if self.slots[i] != Handle::Closed => {
                self.slots[i] = Handle::Closed;
                true
            }
            _ => false,
        }
    }
    pub fn live(&self) -> usize {
        self.slots.iter().filter(|s| **s != Handle::Closed).count()
    }
    pub fn close_all(&mut self) -> ([i32; HANDLES], usize) {
        let mut out = [-1; HANDLES];
        let mut n = 0;
        for (i, s) in self.slots.iter_mut().enumerate() {
            if *s != Handle::Closed {
                *s = Handle::Closed;
                out[n] = i as i32;
                n += 1;
            }
        }
        (out, n)
    }
}
