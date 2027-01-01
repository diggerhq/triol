//! The physical key table (generated from tools/keytable.py) and modifier flag values.
pub use crate::keys_gen::{END_MARKER, FUNCTION, KEYS, MODS, NONCOALESCED, NUMERIC_PAD};

/// How a key produces its NSEvent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Characters from the layout.
    Char,
    /// Keypad; characters from the layout unless the value is non-zero (a fixed character).
    Pad(u32),
    /// A fixed character on every layout.
    Fixed(u32),
    /// A function key: private-use NSF character.
    Fn(u32),
    /// A modifier: flagsChanged only.
    Mod,
    /// A Japanese input-mode key, handed to the input method.
    Ime,
    /// Volume / mute: NSSystemDefined with this NX_KEYTYPE.
    Media(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub evdev: u16,
    pub hid: u16,
    /// macOS virtual key code on an ANSI keyboard (see `layout::mac_code`).
    pub mac: u16,
    pub class: Class,
}

#[derive(Clone, Copy, Debug)]
pub struct Mod {
    pub evdev: u16,
    /// Device-independent flag (NSEventModifierFlag*).
    pub flag: u64,
    /// Device-dependent bit (left/right).
    pub device: u64,
}

pub const SHIFT: u64 = 0x2_0000;
pub const CONTROL: u64 = 0x4_0000;
pub const OPTION: u64 = 0x8_0000;
pub const COMMAND: u64 = 0x10_0000;
pub const CAPS: u64 = 0x1_0000;

pub fn key(evdev: u16) -> Option<&'static Key> {
    KEYS.binary_search_by_key(&evdev, |k| k.evdev)
        .ok()
        .map(|i| &KEYS[i])
}

/// The modifier row for a key, after the Option/Command negative control if built with it.
pub fn modifier(evdev: u16) -> Option<Mod> {
    let m = *MODS.iter().find(|m| m.evdev == evdev)?;
    if cfg!(feature = "swap-option-command") {
        let (flag, device) = match (m.flag, m.device) {
            (OPTION, 0x20) => (COMMAND, 0x08),
            (OPTION, 0x40) => (COMMAND, 0x10),
            (COMMAND, 0x08) => (OPTION, 0x20),
            (COMMAND, 0x10) => (OPTION, 0x40),
            other => other,
        };
        return Some(Mod { flag, device, ..m });
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_sorted_and_unique() {
        assert!(KEYS.windows(2).all(|w| w[0].evdev < w[1].evdev));
        for m in MODS {
            assert_eq!(key(m.evdev).map(|k| k.class), Some(Class::Mod));
        }
    }
}
