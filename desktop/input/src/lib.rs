//! X04: input devices and keyboard layouts.
//!
//! virtio-input device (`virtio_input`) -> evdev events (`evdev`) -> [`Input`], which owns the
//! keyboard translator (`keyboard`, layouts from `layout`), the pointer (`pointer`) and the
//! trackpad gesture recogniser (`touch`), and yields [`nsevent::NsEvent`] records. `encode`
//! writes one record as the ASCII line the guest harness and the host model compare. `ime` is
//! the input-method hook between key events and text.
#![cfg_attr(not(test), no_std)]

pub mod compose;
pub mod encode;
pub mod evdev;
pub mod ime;
pub mod keyboard;
pub mod keys;
#[rustfmt::skip]
mod keys_gen;
pub mod layout;
#[rustfmt::skip]
mod layouts_gen;
pub mod nsevent;
pub mod pointer;
pub mod touch;
pub mod virtio_input;

use evdev::{Event, EV_ABS, EV_KEY, EV_SYN};
use nsevent::NsEvent;

pub use layouts_gen::ALL as LAYOUTS;

/// What a device is, from its virtio-input capability bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
    Tablet,
    Touch,
}

/// One result of feeding an evdev event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Event(NsEvent),
    /// An event with no macOS equivalent: (evdev type, code). Reported, never dropped.
    Unsupported(u16, u16),
    /// The harness end marker key (F24) was pressed.
    End,
}

/// Absolute axis range reported by a device (virtio-input ABS_INFO).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbsRange {
    pub min: i32,
    pub max: i32,
}

impl AbsRange {
    /// QEMU's range for tablet and multitouch axes.
    pub const QEMU: AbsRange = AbsRange {
        min: 0,
        max: 0x7fff,
    };

    /// Map a raw value to centipoints along `points` (clamped to the range).
    pub fn scale(&self, v: i32, points: i32) -> i32 {
        let span = (self.max as i64 - self.min as i64).max(1);
        let v = (v.clamp(self.min, self.max) as i64 - self.min as i64) * points as i64 * 100;
        (v / span) as i32
    }
}

/// All devices of one seat, sharing the modifier state.
pub struct Input {
    pub keyboard: keyboard::Keyboard,
    pub pointer: pointer::Pointer,
    pub touch: touch::Touch,
    pub tablet_x: AbsRange,
    pub tablet_y: AbsRange,
}

impl Input {
    pub fn new(layout: &'static layout::Layout) -> Self {
        Self {
            keyboard: keyboard::Keyboard::new(layout),
            pointer: pointer::Pointer::new(),
            touch: touch::Touch::new(AbsRange::QEMU, AbsRange::QEMU),
            tablet_x: AbsRange::QEMU,
            tablet_y: AbsRange::QEMU,
        }
    }

    /// Feed one evdev event from a device of `kind`; `out` receives zero or more results.
    pub fn feed(&mut self, kind: DeviceKind, ev: Event, out: &mut dyn FnMut(Output)) {
        let flags = self.keyboard.flags();
        match kind {
            DeviceKind::Keyboard => match ev.kind {
                EV_KEY => {
                    let o = self.keyboard.key(ev.code, ev.value);
                    if let Some(o) = o {
                        out(o);
                    }
                }
                EV_SYN | evdev::EV_MSC | evdev::EV_LED | evdev::EV_REP => {}
                _ => out(Output::Unsupported(ev.kind, ev.code)),
            },
            DeviceKind::Mouse | DeviceKind::Tablet => match ev.kind {
                EV_ABS if kind == DeviceKind::Tablet => {
                    let (r, axis) = match ev.code {
                        evdev::ABS_X => (self.tablet_x, 0),
                        evdev::ABS_Y => (self.tablet_y, 1),
                        _ => return out(Output::Unsupported(ev.kind, ev.code)),
                    };
                    let size = if axis == 0 {
                        pointer::SCREEN_W
                    } else {
                        pointer::SCREEN_H
                    };
                    self.pointer.abs(axis, r.scale(ev.value, size));
                }
                _ => self.pointer.feed(ev, flags, out),
            },
            DeviceKind::Touch => {
                let p = &mut self.pointer;
                self.touch.feed(ev, p, flags, out)
            }
        }
    }
}
