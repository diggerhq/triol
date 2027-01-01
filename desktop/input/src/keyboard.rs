//! Keyboard translator: evdev key events -> keyDown / keyUp / flagsChanged NSEvents.
//!
//! Level choice follows the Mac model: Shift selects level 2, Option level 3, both level 4.
//! A key with fewer levels ignores the modifiers its levels do not cover (as an xkb TWO_LEVEL
//! or ONE_LEVEL type does). Caps Lock upper-cases `characters` only. Control maps @, A-Z,
//! [ \ ] ^ _ (either case) to C0 controls in `characters`. `charactersIgnoringModifiers` is the
//! Shift-only level with no Caps, Control or dead-key processing. Command changes no
//! character.
use crate::compose::compose;
use crate::keys::{self, Class, CAPS, COMMAND, CONTROL, FUNCTION, NONCOALESCED, NUMERIC_PAD};
use crate::keys::{OPTION, SHIFT};
use crate::layout::{Layout, DEAD};
use crate::nsevent::{Chars, NsEvent, KEY_DOWN, KEY_UP};
use crate::Output;

const SHIFT_BITS: u64 = 0x2 | 0x4;
const CONTROL_BITS: u64 = 0x1 | 0x2000;
const OPTION_BITS: u64 = 0x20 | 0x40;
const COMMAND_BITS: u64 = 0x8 | 0x10;

pub struct Keyboard {
    layout: &'static Layout,
    device: u64,
    caps: bool,
    /// Pending dead key (its spacing accent), 0 when none.
    dead: u32,
}

impl Keyboard {
    pub fn new(layout: &'static Layout) -> Self {
        Self {
            layout,
            device: 0,
            caps: false,
            dead: 0,
        }
    }

    pub fn layout(&self) -> &'static Layout {
        self.layout
    }

    /// Current modifierFlags (device-independent | device-dependent | non-coalesced).
    pub fn flags(&self) -> u64 {
        let mut f = self.device | NONCOALESCED;
        for (bits, flag) in [
            (SHIFT_BITS, SHIFT),
            (CONTROL_BITS, CONTROL),
            (OPTION_BITS, OPTION),
            (COMMAND_BITS, COMMAND),
        ] {
            if self.device & bits != 0 {
                f |= flag;
            }
        }
        if self.caps {
            f |= CAPS;
        }
        f
    }

    /// One EV_KEY event (value 1 press, 0 release, 2 autorepeat).
    pub fn key(&mut self, code: u16, value: i32) -> Option<Output> {
        if code == keys::END_MARKER {
            return (value == 1).then_some(Output::End);
        }
        let Some(key) = keys::key(code) else {
            return (value == 1).then_some(Output::Unsupported(crate::evdev::EV_KEY, code));
        };
        if value == 2 {
            // Autorepeat is not reproduced yet (see README); repeats are dropped.
            return None;
        }
        let down = value == 1;
        let mac = self.layout.mac_code(key);
        let kind = if down { KEY_DOWN } else { KEY_UP };
        let (chars, ign, extra) = match key.class {
            Class::Mod => {
                let m = keys::modifier(code)?;
                if m.flag == CAPS {
                    if !down {
                        return None;
                    }
                    self.caps = !self.caps;
                } else if down {
                    self.device |= m.device;
                } else {
                    self.device &= !m.device;
                }
                return Some(Output::Event(NsEvent::Flags {
                    code: mac,
                    flags: self.flags(),
                }));
            }
            Class::Media(nx) => {
                let state = if down { 0xa } else { 0xb };
                return Some(Output::Event(NsEvent::System {
                    subtype: 8,
                    data1: nx << 16 | state << 8,
                    flags: self.flags(),
                }));
            }
            Class::Fixed(c) => (Chars::one(c), Chars::one(c), 0),
            Class::Fn(c) => {
                let arrow = (0xf700..=0xf703).contains(&c);
                let pad = if arrow { NUMERIC_PAD } else { 0 };
                (Chars::one(c), Chars::one(c), FUNCTION | pad)
            }
            Class::Ime => (Chars::EMPTY, Chars::EMPTY, 0),
            Class::Pad(fixed) => {
                let c = if fixed != 0 {
                    fixed
                } else {
                    self.layout.levels(code).map_or(0, |l| l[0])
                };
                let s = if c == 0 { Chars::EMPTY } else { Chars::one(c) };
                let f = if fixed == 0xf739 { FUNCTION } else { 0 };
                (s, s, NUMERIC_PAD | f)
            }
            Class::Char => self.characters(code, down),
        };
        Some(Output::Event(NsEvent::Key {
            kind,
            code: mac,
            flags: self.flags() | extra,
            chars,
            ign,
        }))
    }

    fn level_char(levels: &[u32; 4], shift: bool, option: bool) -> u32 {
        let n = levels.iter().rposition(|&c| c != 0).map_or(0, |i| i + 1);
        let mut lvl = (shift as usize) | (option as usize) << 1;
        if n <= 2 {
            lvl &= 1;
        }
        if n <= 1 {
            lvl = 0;
        }
        levels[lvl]
    }

    fn characters(&mut self, code: u16, down: bool) -> (Chars, Chars, u64) {
        let Some(levels) = self.layout.levels(code) else {
            return (Chars::EMPTY, Chars::EMPTY, 0);
        };
        let f = self.flags();
        let shift = f & SHIFT != 0;
        let option = f & OPTION != 0;
        let control = f & CONTROL != 0;
        let command = f & COMMAND != 0;
        let c = Self::level_char(&levels, shift, option);
        let ign_c = Self::level_char(&levels, shift, false);
        let ign = match ign_c {
            0 => Chars::EMPTY,
            x => Chars::one(x & !DEAD),
        };
        if c == 0 {
            return (Chars::EMPTY, ign, 0);
        }
        let mut ch = c & !DEAD;
        let dead = c & DEAD != 0;
        if !down {
            let s = if dead { Chars::EMPTY } else { Chars::one(ch) };
            return (s, ign, 0);
        }
        if dead && !control && !command {
            if self.dead == 0 {
                self.dead = ch;
                return (Chars::EMPTY, ign, 0);
            }
            let first = core::mem::take(&mut self.dead);
            let mut s = Chars::one(first);
            if first != ch {
                s.push(ch);
            }
            return (s, ign, 0);
        }
        if self.caps {
            ch = upper(ch);
        }
        if control {
            ch = match ch {
                0x40..=0x5f => ch & 0x1f,
                0x61..=0x7a => ch & 0x1f,
                _ => ch,
            };
        }
        if self.dead != 0 && !control && !command {
            let accent = core::mem::take(&mut self.dead);
            if ch == 0x20 {
                return (Chars::one(accent), ign, 0);
            }
            if let Some(r) = compose(accent, ch) {
                return (Chars::one(r), ign, 0);
            }
            let mut s = Chars::one(accent);
            s.push(ch);
            return (s, ign, 0);
        }
        (Chars::one(ch), ign, 0)
    }
}

fn upper(c: u32) -> u32 {
    let Some(ch) = char::from_u32(c) else {
        return c;
    };
    if !ch.is_lowercase() {
        return c;
    }
    let mut u = ch.to_uppercase();
    match (u.next(), u.next()) {
        (Some(x), None) => x as u32,
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Layout;

    fn ev(o: Option<Output>) -> NsEvent {
        match o {
            Some(Output::Event(e)) => e,
            other => panic!("{other:?}"),
        }
    }

    fn chars(o: Option<Output>) -> (u16, u64, Vec<u32>, Vec<u32>) {
        match ev(o) {
            NsEvent::Key {
                code,
                flags,
                chars,
                ign,
                ..
            } => (
                code,
                flags,
                chars.as_slice().to_vec(),
                ign.as_slice().to_vec(),
            ),
            e => panic!("{e:?}"),
        }
    }

    fn kb(id: &str) -> Keyboard {
        Keyboard::new(Layout::by_id(id).unwrap())
    }

    #[test]
    fn us_letters_and_shift() {
        let mut k = kb("us");
        assert_eq!(chars(k.key(30, 1)), (0x00, 0x100, vec![0x61], vec![0x61]));
        assert_eq!(
            ev(k.key(42, 1)),
            NsEvent::Flags {
                code: 0x38,
                flags: 0x20102
            }
        );
        assert_eq!(chars(k.key(3, 1)), (0x13, 0x20102, vec![0x40], vec![0x40]));
        k.key(42, 0);
        assert_eq!(k.flags(), 0x100);
    }

    #[test]
    fn option_and_command_flags() {
        let mut k = kb("us");
        assert_eq!(
            ev(k.key(56, 1)),
            NsEvent::Flags {
                code: 0x3a,
                flags: 0x80120
            }
        );
        k.key(56, 0);
        let e = ev(k.key(125, 1));
        assert_eq!(
            e,
            NsEvent::Flags {
                code: 0x37,
                flags: 0x100108
            },
            "built with swap-option-command? run tests without features"
        );
        // Command leaves characters alone.
        assert_eq!(chars(k.key(23, 1)).2, vec![0x69]);
    }

    #[test]
    fn control_codes_and_caps() {
        let mut k = kb("us");
        k.key(29, 1);
        assert_eq!(chars(k.key(46, 1)).2, vec![0x03]);
        k.key(29, 0);
        k.key(58, 1);
        assert_eq!(k.key(58, 0), None);
        let (_, f, c, i) = chars(k.key(46, 1));
        assert_eq!((f & CAPS, c, i), (CAPS, vec![0x43], vec![0x63]));
    }

    #[test]
    fn german_dead_keys_and_iso_codes() {
        let mut k = kb("de");
        // <AE12> is dead acute: empty characters, then é.
        let (code, _, c, i) = chars(k.key(13, 1));
        assert_eq!((code, c, i), (0x18, vec![], vec![0xb4]));
        k.key(13, 0);
        assert_eq!(chars(k.key(18, 1)).2, vec![0xe9]);
        // Dead + space gives the spacing accent.
        k.key(13, 1);
        assert_eq!(chars(k.key(57, 1)).2, vec![0xb4]);
        // ISO: the key left of 1 is kVK_ISO_Section, <LSGT> is kVK_ANSI_Grave.
        assert_eq!(chars(k.key(86, 1)).0, 0x32);
        // y/z swapped, ß on <AE11>, Option+l = @.
        assert_eq!(chars(k.key(21, 1)).2, vec![0x7a]);
        assert_eq!(chars(k.key(12, 1)).2, vec![0xdf]);
        k.key(56, 1);
        assert_eq!(chars(k.key(38, 1)).2, vec![0x40]);
    }

    #[test]
    fn japanese_jis_keys() {
        let mut k = kb("jp");
        assert_eq!(chars(k.key(124, 1)), (0x5d, 0x100, vec![0xa5], vec![0xa5]));
        assert_eq!(chars(k.key(89, 1)).2, vec![0x5f]);
        assert_eq!(chars(k.key(26, 1)).2, vec![0x40]);
        let (code, f, c, _) = chars(k.key(95, 1));
        assert_eq!((code, f & NUMERIC_PAD, c), (0x5f, NUMERIC_PAD, vec![0x2c]));
        assert_eq!(chars(k.key(122, 1)).0, 0x68);
    }

    #[test]
    fn unsupported_and_end() {
        let mut k = kb("us");
        assert_eq!(k.key(148, 1), Some(Output::Unsupported(1, 148)));
        assert_eq!(k.key(148, 0), None);
        assert_eq!(k.key(194, 1), Some(Output::End));
    }

    #[test]
    fn arrows_function_keys_media() {
        let mut k = kb("us");
        let (code, f, c, _) = chars(k.key(103, 1));
        assert_eq!(
            (code, f, c),
            (0x7e, 0x100 | FUNCTION | NUMERIC_PAD, vec![0xf700])
        );
        assert_eq!(chars(k.key(59, 1)).1, 0x100 | FUNCTION);
        assert_eq!(
            ev(k.key(115, 1)),
            NsEvent::System {
                subtype: 8,
                data1: 0x0a00,
                flags: 0x100
            }
        );
    }
}
