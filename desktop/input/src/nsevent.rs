//! NSEvent records: the fields a Mac capture reports and the guest must reproduce.
//!
//! Locations are in hundredths of a point with Cocoa's bottom-left origin on the stub screen
//! (`pointer::SCREEN_W` x `pointer::SCREEN_H`); deltas are hundredths of a point (or of a
//! line for non-precise scrolling); magnification is in 1/10000.

pub const LEFT_MOUSE_DOWN: u8 = 1;
pub const LEFT_MOUSE_UP: u8 = 2;
pub const RIGHT_MOUSE_DOWN: u8 = 3;
pub const RIGHT_MOUSE_UP: u8 = 4;
pub const MOUSE_MOVED: u8 = 5;
pub const LEFT_MOUSE_DRAGGED: u8 = 6;
pub const RIGHT_MOUSE_DRAGGED: u8 = 7;
pub const KEY_DOWN: u8 = 10;
pub const KEY_UP: u8 = 11;
pub const FLAGS_CHANGED: u8 = 12;
pub const SYSTEM_DEFINED: u8 = 14;
pub const SCROLL_WHEEL: u8 = 22;
pub const OTHER_MOUSE_DOWN: u8 = 25;
pub const OTHER_MOUSE_UP: u8 = 26;
pub const OTHER_MOUSE_DRAGGED: u8 = 27;
pub const MAGNIFY: u8 = 30;

pub const PHASE_NONE: u8 = 0;
pub const PHASE_BEGAN: u8 = 1;
pub const PHASE_CHANGED: u8 = 4;
pub const PHASE_ENDED: u8 = 8;

/// Up to four Unicode scalars (an NSString of a key event).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Chars {
    len: u8,
    c: [u32; 4],
}

impl Chars {
    pub const EMPTY: Chars = Chars { len: 0, c: [0; 4] };

    pub fn one(c: u32) -> Self {
        let mut s = Self::EMPTY;
        s.push(c);
        s
    }

    pub fn push(&mut self, c: u32) {
        if (self.len as usize) < self.c.len() {
            self.c[self.len as usize] = c;
            self.len += 1;
        }
    }

    pub fn as_slice(&self) -> &[u32] {
        &self.c[..self.len as usize]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NsEvent {
    /// keyDown / keyUp.
    Key {
        kind: u8,
        code: u16,
        flags: u64,
        chars: Chars,
        ign: Chars,
    },
    /// flagsChanged.
    Flags { code: u16, flags: u64 },
    /// Mouse down/up/moved/dragged; `button` is NSEvent.buttonNumber.
    Mouse {
        kind: u8,
        button: u8,
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        clicks: u8,
        flags: u64,
    },
    /// scrollWheel: `precise` is hasPreciseScrollingDeltas.
    Scroll {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        precise: bool,
        phase: u8,
        flags: u64,
    },
    /// magnify.
    Magnify {
        x: i32,
        y: i32,
        m: i32,
        phase: u8,
        flags: u64,
    },
    /// NSSystemDefined (subtype 8: volume/mute keys).
    System { subtype: u8, data1: u32, flags: u64 },
}
