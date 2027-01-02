//! Pipe buffers: one bounded byte ring per pipe, with reader and writer counts.
//!
//! Capacity is xnu's `PIPE_SIZE` (16384, `bsd/sys/pipe.h`); writes of at most `PIPE_BUF`
//! (512, `bsd/sys/syslimits.h`) bytes are atomic. xnu may grow a busy pipe towards
//! `BIG_PIPE_SIZE` (64 KiB); this buffer does not grow (see README, divergences).

pub const PIPE_SIZE: usize = 16384;
pub const PIPE_BUF: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Io {
    /// The call moved this many bytes (0 on a read means end of file).
    Done(usize),
    /// The caller must sleep and retry the call after a wake.
    Block,
    /// The writer was killed by `SIGPIPE`: no reader was left.
    Killed,
}

pub struct Pipe {
    buf: [u8; PIPE_SIZE],
    head: usize,
    len: usize,
    pub(crate) readers: u16,
    pub(crate) writers: u16,
}

impl Pipe {
    pub(crate) const EMPTY: Pipe = Pipe {
        buf: [0; PIPE_SIZE],
        head: 0,
        len: 0,
        readers: 0,
        writers: 0,
    };

    pub(crate) fn live(&self) -> bool {
        self.readers != 0 || self.writers != 0
    }

    pub(crate) fn reset(&mut self) {
        self.head = 0;
        self.len = 0;
        self.readers = 0;
        self.writers = 0;
    }

    pub fn buffered(&self) -> usize {
        self.len
    }

    /// Reads available bytes; EOF once empty with no writers; otherwise blocks.
    pub(crate) fn read(&mut self, out: &mut [u8]) -> Io {
        if out.is_empty() {
            return Io::Done(0);
        }
        if self.len == 0 {
            return if self.writers == 0 {
                Io::Done(0)
            } else {
                Io::Block
            };
        }
        let n = out.len().min(self.len);
        for (i, b) in out.iter_mut().take(n).enumerate() {
            *b = self.buf[(self.head + i) % PIPE_SIZE];
        }
        self.head = (self.head + n) % PIPE_SIZE;
        self.len -= n;
        if self.len == 0 {
            self.head = 0;
        }
        Io::Done(n)
    }

    /// Writes with readers present (the caller handles "no readers"). At most `PIPE_BUF`
    /// bytes go in whole or not at all; a larger write takes what fits and the BSD layer
    /// loops on the rest, blocking in between.
    pub(crate) fn write(&mut self, src: &[u8]) -> Io {
        if src.is_empty() {
            return Io::Done(0);
        }
        let free = PIPE_SIZE - self.len;
        let n = if src.len() <= PIPE_BUF {
            if free < src.len() {
                return Io::Block;
            }
            src.len()
        } else {
            if free == 0 {
                return Io::Block;
            }
            free.min(src.len())
        };
        for (i, b) in src.iter().take(n).enumerate() {
            self.buf[(self.head + self.len + i) % PIPE_SIZE] = *b;
        }
        self.len += n;
        Io::Done(n)
    }
}
