//! `struct termios` and `struct winsize` with explicit Darwin arm64 wire layouts.
//!
//! Layout of `struct termios` (72 bytes, little-endian): `c_iflag`, `c_oflag`, `c_cflag`,
//! `c_lflag` as u64 at 0, 8, 16, 24; `c_cc[20]` at 32; 4 bytes of padding at 52; `c_ispeed`
//! at 56 and `c_ospeed` at 64 as u64. Input bytes are never cast to a host struct.

use crate::consts::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Termios {
    pub iflag: u64,
    pub oflag: u64,
    pub cflag: u64,
    pub lflag: u64,
    pub cc: [u8; NCCS],
    pub ispeed: u64,
    pub ospeed: u64,
}

impl Default for Termios {
    fn default() -> Self {
        Self::TTYDEF
    }
}

fn get64(b: &[u8; TERMIOS_SIZE], at: usize) -> u64 {
    let mut w = [0u8; 8];
    w.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(w)
}

impl Termios {
    /// The state of a freshly opened terminal (`ttydefaults.h`).
    pub const TTYDEF: Termios = Termios {
        iflag: TTYDEF_IFLAG,
        oflag: TTYDEF_OFLAG,
        cflag: TTYDEF_CFLAG,
        lflag: TTYDEF_LFLAG,
        cc: TTYDEF_CC,
        ispeed: TTYDEF_SPEED,
        ospeed: TTYDEF_SPEED,
    };

    pub fn to_bytes(&self) -> [u8; TERMIOS_SIZE] {
        let mut b = [0u8; TERMIOS_SIZE];
        b[0..8].copy_from_slice(&self.iflag.to_le_bytes());
        b[8..16].copy_from_slice(&self.oflag.to_le_bytes());
        b[16..24].copy_from_slice(&self.cflag.to_le_bytes());
        b[24..32].copy_from_slice(&self.lflag.to_le_bytes());
        b[32..52].copy_from_slice(&self.cc);
        b[56..64].copy_from_slice(&self.ispeed.to_le_bytes());
        b[64..72].copy_from_slice(&self.ospeed.to_le_bytes());
        b
    }

    /// Padding bytes 52..56 are ignored, as the kernel ignores them.
    pub fn from_bytes(b: &[u8; TERMIOS_SIZE]) -> Termios {
        let mut cc = [0u8; NCCS];
        cc.copy_from_slice(&b[32..52]);
        Termios {
            iflag: get64(b, 0),
            oflag: get64(b, 8),
            cflag: get64(b, 16),
            lflag: get64(b, 24),
            cc,
            ispeed: get64(b, 56),
            ospeed: get64(b, 64),
        }
    }

    /// What libc's `cfmakeraw` does, for tests and the scripted session.
    pub fn make_raw(&mut self) {
        self.iflag &= !(IMAXBEL
            | IXOFF
            | INPCK
            | BRKINT
            | PARMRK
            | ISTRIP
            | INLCR
            | IGNCR
            | ICRNL
            | IXON
            | IGNPAR);
        self.iflag |= IGNBRK;
        self.oflag &= !OPOST;
        self.cflag &= !(CSIZE | PARENB);
        self.cflag |= CS8 | CREAD;
        self.lflag &=
            !(ECHO | ECHOE | ECHOK | ECHONL | ICANON | ISIG | IEXTEN | NOFLSH | TOSTOP | PENDIN);
        self.cc[VMIN] = 1;
        self.cc[VTIME] = 0;
    }

    pub fn has_l(&self, f: u64) -> bool {
        self.lflag & f != 0
    }
    pub fn has_i(&self, f: u64) -> bool {
        self.iflag & f != 0
    }
    pub fn has_o(&self, f: u64) -> bool {
        self.oflag & f != 0
    }
    /// True if `c` is the enabled control character in slot `idx`.
    pub fn is_cc(&self, idx: usize, c: u8) -> bool {
        self.cc[idx] != VDISABLE && self.cc[idx] == c
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Winsize {
    pub row: u16,
    pub col: u16,
    pub xpixel: u16,
    pub ypixel: u16,
}

impl Winsize {
    pub fn to_bytes(&self) -> [u8; WINSIZE_SIZE] {
        let mut b = [0u8; WINSIZE_SIZE];
        b[0..2].copy_from_slice(&self.row.to_le_bytes());
        b[2..4].copy_from_slice(&self.col.to_le_bytes());
        b[4..6].copy_from_slice(&self.xpixel.to_le_bytes());
        b[6..8].copy_from_slice(&self.ypixel.to_le_bytes());
        b
    }
    pub fn from_bytes(b: &[u8; WINSIZE_SIZE]) -> Winsize {
        let h = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        Winsize {
            row: h(0),
            col: h(2),
            xpixel: h(4),
            ypixel: h(6),
        }
    }
}
