//! Replayed input, wire format v0 and v1.
//!
//! The host runner writes this after the 16 challenge bytes of A01's input
//! page (guest physical `0x41000010`). All fields little-endian:
//!
//! ```text
//! 0   4  magic "X3IN"
//! 4   2  version, 0 or 1
//! 6   2  record count n (at most MAX_RECORDS)
//! 8   8n records: kind u8, code u8, x u16, y u16, reserved u16 (zero)
//! ```
//!
//! Kinds: 1 click at (x, y), 2 key down `code`, 3 key up `code`,
//! 4 checkpoint `x` (id), 5 end. Version 1 adds 6 auto-hide (code 0/1)
//! and 7 motion (x,y). Key codes are [`Key`]. Anything else is
//! rejected; the last record must be `end`.

use alloc::vec::Vec;

pub const MAGIC: [u8; 4] = *b"X3IN";
pub const HEADER: usize = 8;
pub const RECORD: usize = 8;
pub const MAX_RECORDS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Super,
    Tab,
    Q,
    N,
    Esc,
}

impl Key {
    pub fn from_code(c: u8) -> Option<Key> {
        Some(match c {
            1 => Key::Super,
            2 => Key::Tab,
            3 => Key::Q,
            4 => Key::N,
            5 => Key::Esc,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Click { x: u16, y: u16 },
    KeyDown(Key),
    KeyUp(Key),
    Checkpoint(u16),
    AutoHide(bool),
    Motion { x: u16, y: u16 },
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    Short,
    Magic,
    Version,
    TooMany,
    Kind(usize),
    Key(usize),
    Reserved(usize),
    Bounds(usize),
    NoEnd,
}

impl InputError {
    pub fn name(&self) -> &'static str {
        match self {
            InputError::Short => "INPUT_SHORT",
            InputError::Magic => "INPUT_MAGIC",
            InputError::Version => "INPUT_VERSION",
            InputError::TooMany => "INPUT_TOO_MANY",
            InputError::Kind(_) => "INPUT_KIND",
            InputError::Key(_) => "INPUT_KEY",
            InputError::Reserved(_) => "INPUT_RESERVED",
            InputError::Bounds(_) => "INPUT_BOUNDS",
            InputError::NoEnd => "INPUT_NO_END",
        }
    }
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

/// Decodes a whole script. `bytes` may be longer than the script.
pub fn parse(bytes: &[u8]) -> Result<Vec<Event>, InputError> {
    if bytes.len() < HEADER {
        return Err(InputError::Short);
    }
    if bytes[..4] != MAGIC {
        return Err(InputError::Magic);
    }
    let version = u16_at(bytes, 4);
    if version > 1 {
        return Err(InputError::Version);
    }
    let n = u16_at(bytes, 6) as usize;
    if n > MAX_RECORDS {
        return Err(InputError::TooMany);
    }
    // n <= MAX_RECORDS, so this cannot overflow.
    if bytes.len() < HEADER + n * RECORD {
        return Err(InputError::Short);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = &bytes[HEADER + i * RECORD..HEADER + (i + 1) * RECORD];
        let (kind, code, x, y) = (r[0], r[1], u16_at(r, 2), u16_at(r, 4));
        if u16_at(r, 6) != 0 {
            return Err(InputError::Reserved(i));
        }
        let key = || Key::from_code(code).ok_or(InputError::Key(i));
        let ev = match kind {
            1 | 7 if kind == 1 || version == 1 => {
                if x as usize >= crate::layout::WIDTH || y as usize >= crate::layout::HEIGHT {
                    return Err(InputError::Bounds(i));
                }
                if kind == 1 {
                    Event::Click { x, y }
                } else if code == 0 {
                    Event::Motion { x, y }
                } else {
                    return Err(InputError::Reserved(i));
                }
            }
            6 if version == 1 => {
                if code > 1 || x != 0 || y != 0 {
                    return Err(InputError::Reserved(i));
                }
                Event::AutoHide(code == 1)
            }
            2 => Event::KeyDown(key()?),
            3 => Event::KeyUp(key()?),
            4 => Event::Checkpoint(x),
            5 => Event::End,
            _ => return Err(InputError::Kind(i)),
        };
        out.push(ev);
    }
    if out.last() != Some(&Event::End) {
        return Err(InputError::NoEnd);
    }
    Ok(out)
}

/// Encodes a script (host tools and tests).
pub fn encode(events: &[Event]) -> Vec<u8> {
    let mut b = Vec::with_capacity(HEADER + events.len() * RECORD);
    b.extend_from_slice(&MAGIC);
    let extended = events
        .iter()
        .any(|e| matches!(e, Event::AutoHide(_) | Event::Motion { .. }));
    b.extend_from_slice(&u16::from(extended).to_le_bytes());
    b.extend_from_slice(&(events.len() as u16).to_le_bytes());
    for e in events {
        let code = |k: Key| match k {
            Key::Super => 1,
            Key::Tab => 2,
            Key::Q => 3,
            Key::N => 4,
            Key::Esc => 5,
        };
        let (kind, c, x, y) = match *e {
            Event::Click { x, y } => (1u8, 0u8, x, y),
            Event::KeyDown(k) => (2, code(k), 0, 0),
            Event::KeyUp(k) => (3, code(k), 0, 0),
            Event::Checkpoint(id) => (4, 0, id, 0),
            Event::End => (5, 0, 0, 0),
            Event::AutoHide(on) => (6, on.into(), 0, 0),
            Event::Motion { x, y } => (7, 0, x, y),
        };
        b.extend_from_slice(&[kind, c]);
        b.extend_from_slice(&x.to_le_bytes());
        b.extend_from_slice(&y.to_le_bytes());
        b.extend_from_slice(&[0, 0]);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let ev = [
            Event::Click { x: 20, y: 60 },
            Event::KeyDown(Key::Super),
            Event::KeyUp(Key::Tab),
            Event::Checkpoint(7),
            Event::End,
        ];
        let mut b = encode(&ev);
        b.extend_from_slice(&[0xaa; 40]); // trailing page bytes are ignored
        assert_eq!(parse(&b).unwrap(), ev);
    }

    #[test]
    fn launcher_input() {
        let events = [
            Event::AutoHide(true),
            Event::Motion { x: 0, y: 28 },
            Event::End,
        ];
        let mut b = encode(&events);
        assert_eq!(parse(&b).unwrap(), events);
        b[4] = 0;
        assert_eq!(parse(&b), Err(InputError::Kind(0)));
        b[4] = 1;
        b[9] = 2;
        assert_eq!(parse(&b), Err(InputError::Reserved(0)));
        b[9] = 0;
        b[20..22].copy_from_slice(&600u16.to_le_bytes());
        assert_eq!(parse(&b), Err(InputError::Bounds(1)));
    }

    #[test]
    fn rejects_bad_scripts() {
        let good = encode(&[Event::Click { x: 1, y: 1 }, Event::End]);
        assert_eq!(parse(&good[..7]), Err(InputError::Short));
        assert_eq!(parse(&good[..good.len() - 1]), Err(InputError::Short));
        let mut b = good.clone();
        b[0] = b'Y';
        assert_eq!(parse(&b), Err(InputError::Magic));
        let mut b = good.clone();
        b[4] = 2;
        assert_eq!(parse(&b), Err(InputError::Version));
        let mut b = good.clone();
        b[6..8].copy_from_slice(&(MAX_RECORDS as u16 + 1).to_le_bytes());
        assert_eq!(parse(&b), Err(InputError::TooMany));
        let mut b = good.clone();
        b[8] = 9;
        assert_eq!(parse(&b), Err(InputError::Kind(0)));
        let mut b = good.clone();
        b[10..12].copy_from_slice(&800u16.to_le_bytes());
        assert_eq!(parse(&b), Err(InputError::Bounds(0)));
        let mut b = good.clone();
        b[14] = 1;
        assert_eq!(parse(&b), Err(InputError::Reserved(0)));
        let b = encode(&[Event::KeyDown(Key::Tab)]);
        assert_eq!(parse(&b), Err(InputError::NoEnd));
        let mut b = encode(&[Event::KeyDown(Key::Tab), Event::End]);
        b[9] = 77;
        assert_eq!(parse(&b), Err(InputError::Key(0)));
    }
}
