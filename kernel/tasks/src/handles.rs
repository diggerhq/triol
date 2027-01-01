//! Fixed table of test handles with deterministic close-on-exit.

/// Table size. v0 opens 0, 1 and 2; the rest exist for tests and later tickets.
pub const HANDLES: usize = 8;

/// What a descriptor refers to. v0 has no files: only the two output streams and a
/// read-only stdin with no data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Closed,
    Stdin,
    Stdout,
    Stderr,
    /// A test handle with an opaque tag.
    Test(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handles {
    slots: [Handle; HANDLES],
}

impl Handles {
    /// A fresh task's table: 0 stdin, 1 stdout, 2 stderr, everything else closed.
    pub const fn v0() -> Handles {
        let mut slots = [Handle::Closed; HANDLES];
        slots[0] = Handle::Stdin;
        slots[1] = Handle::Stdout;
        slots[2] = Handle::Stderr;
        Handles { slots }
    }
    /// Lookup; negative or out-of-table descriptors are [`Handle::Closed`].
    pub fn get(&self, fd: i32) -> Handle {
        usize::try_from(fd)
            .ok()
            .and_then(|i| self.slots.get(i).copied())
            .unwrap_or(Handle::Closed)
    }
    /// Open `h` at the lowest closed descriptor; `None` when the table is full.
    pub fn open(&mut self, h: Handle) -> Option<i32> {
        if h == Handle::Closed {
            return None;
        }
        let i = self.slots.iter().position(|s| *s == Handle::Closed)?;
        self.slots[i] = h;
        Some(i as i32)
    }
    /// Close one descriptor; false when it was not open.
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
    /// Close everything in ascending descriptor order, whatever the order they were opened
    /// in. Returns the closed descriptors in that order and how many there were.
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
