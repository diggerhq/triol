//! Mouse (relative) and tablet (absolute) pointer -> mouse and scrollWheel NSEvents.
//!
//! The screen is a stub of SCREEN_W x SCREEN_H points until the compositor (X01) supplies the
//! display and key window; events are reported in screen coordinates. No pointer acceleration;
//! clickCount is always 1 (no timestamps on virtio-input events; see README). Scrolling uses
//! macOS's default natural direction.
use crate::evdev::*;
use crate::nsevent::*;
use crate::Output;

pub const SCREEN_W: i32 = 1280;
pub const SCREEN_H: i32 = 800;

pub struct Pointer {
    /// Position in centipoints, top-left origin.
    x: i32,
    y: i32,
    buttons: u8,
    rel: (i32, i32),
    abs: (Option<i32>, Option<i32>),
}

impl Default for Pointer {
    fn default() -> Self {
        Self::new()
    }
}

impl Pointer {
    pub const fn new() -> Self {
        Self {
            x: SCREEN_W * 50,
            y: SCREEN_H * 50,
            buttons: 0,
            rel: (0, 0),
            abs: (None, None),
        }
    }

    /// Cocoa location (bottom-left origin), centipoints.
    pub fn location(&self) -> (i32, i32) {
        (self.x, SCREEN_H * 100 - self.y)
    }

    pub fn abs(&mut self, axis: u8, centi: i32) {
        if axis == 0 {
            self.abs.0 = Some(centi);
        } else {
            self.abs.1 = Some(centi);
        }
    }

    /// Relative motion in centipoints (trackpad single-finger tracking).
    pub fn move_by(&mut self, dx: i32, dy: i32, flags: u64, out: &mut dyn FnMut(Output)) {
        self.rel.0 += dx;
        self.rel.1 += dy;
        self.flush(flags, out);
    }

    pub fn feed(&mut self, ev: Event, flags: u64, out: &mut dyn FnMut(Output)) {
        match (ev.kind, ev.code) {
            (EV_SYN, _) => self.flush(flags, out),
            (EV_REL, REL_X) => self.rel.0 += ev.value * 100,
            (EV_REL, REL_Y) => self.rel.1 += ev.value * 100,
            (EV_REL, REL_WHEEL) | (EV_REL, REL_HWHEEL) => {
                self.flush(flags, out);
                let (dx, dy) = if ev.code == REL_WHEEL {
                    (0, -ev.value * 100)
                } else {
                    (ev.value * 100, 0)
                };
                let (x, y) = self.location();
                out(Output::Event(NsEvent::Scroll {
                    x,
                    y,
                    dx,
                    dy,
                    precise: false,
                    phase: PHASE_NONE,
                    flags,
                }))
            }
            (EV_KEY, BTN_LEFT | BTN_RIGHT | BTN_MIDDLE) => {
                self.flush(flags, out);
                let b = (ev.code - BTN_LEFT) as u8;
                let down = ev.value != 0;
                if down == (self.buttons & 1 << b != 0) {
                    return;
                }
                let kind = match (b, down) {
                    (0, true) => LEFT_MOUSE_DOWN,
                    (0, false) => LEFT_MOUSE_UP,
                    (1, true) => RIGHT_MOUSE_DOWN,
                    (1, false) => RIGHT_MOUSE_UP,
                    (_, true) => OTHER_MOUSE_DOWN,
                    (_, false) => OTHER_MOUSE_UP,
                };
                if down {
                    self.buttons |= 1 << b;
                } else {
                    self.buttons &= !(1 << b);
                }
                let (x, y) = self.location();
                out(Output::Event(NsEvent::Mouse {
                    kind,
                    button: b,
                    x,
                    y,
                    dx: 0,
                    dy: 0,
                    clicks: 1,
                    flags,
                }))
            }
            // QEMU echoes each wheel notch as a gear button release; REL_WHEEL already scrolled.
            (EV_MSC, _) | (EV_KEY, BTN_GEAR_DOWN | BTN_GEAR_UP) => {}
            _ => out(Output::Unsupported(ev.kind, ev.code)),
        }
    }

    fn flush(&mut self, flags: u64, out: &mut dyn FnMut(Output)) {
        let mut nx = self.abs.0.take().unwrap_or(self.x) + self.rel.0;
        let mut ny = self.abs.1.take().unwrap_or(self.y) + self.rel.1;
        self.rel = (0, 0);
        nx = nx.clamp(0, SCREEN_W * 100 - 1);
        ny = ny.clamp(0, SCREEN_H * 100 - 1);
        if (nx, ny) == (self.x, self.y) {
            return;
        }
        let (dx, dy) = (nx - self.x, ny - self.y);
        self.x = nx;
        self.y = ny;
        let (kind, button) = if self.buttons & 1 != 0 {
            (LEFT_MOUSE_DRAGGED, 0)
        } else if self.buttons & 2 != 0 {
            (RIGHT_MOUSE_DRAGGED, 1)
        } else if self.buttons & 4 != 0 {
            (OTHER_MOUSE_DRAGGED, 2)
        } else {
            (MOUSE_MOVED, 0)
        };
        let (x, y) = self.location();
        out(Output::Event(NsEvent::Mouse {
            kind,
            button,
            x,
            y,
            dx,
            dy,
            clicks: 0,
            flags,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: &mut Pointer, evs: &[(u16, u16, i32)]) -> Vec<NsEvent> {
        let mut v = vec![];
        for &(kind, code, value) in evs {
            p.feed(Event { kind, code, value }, 0x100, &mut |o| match o {
                Output::Event(e) => v.push(e),
                o => panic!("{o:?}"),
            });
        }
        v
    }

    #[test]
    fn move_click_drag_wheel() {
        let mut p = Pointer::new();
        let v = run(
            &mut p,
            &[
                (EV_REL, REL_X, 10),
                (EV_REL, REL_Y, -5),
                (EV_SYN, 0, 0),
                (EV_KEY, BTN_LEFT, 1),
                (EV_SYN, 0, 0),
                (EV_REL, REL_X, 3),
                (EV_SYN, 0, 0),
                (EV_KEY, BTN_LEFT, 0),
                (EV_REL, REL_WHEEL, 1),
            ],
        );
        assert_eq!(v.len(), 5);
        assert!(matches!(
            v[0],
            NsEvent::Mouse {
                kind: MOUSE_MOVED,
                x: 65000,
                y: 40500,
                dx: 1000,
                dy: -500,
                ..
            }
        ));
        assert!(matches!(
            v[1],
            NsEvent::Mouse {
                kind: LEFT_MOUSE_DOWN,
                clicks: 1,
                ..
            }
        ));
        assert!(matches!(
            v[2],
            NsEvent::Mouse {
                kind: LEFT_MOUSE_DRAGGED,
                dx: 300,
                ..
            }
        ));
        assert!(matches!(
            v[3],
            NsEvent::Mouse {
                kind: LEFT_MOUSE_UP,
                ..
            }
        ));
        assert!(matches!(
            v[4],
            NsEvent::Scroll {
                dy: -100,
                precise: false,
                ..
            }
        ));
    }

    #[test]
    fn clamps_to_screen() {
        let mut p = Pointer::new();
        let v = run(&mut p, &[(EV_REL, REL_X, -5000), (EV_SYN, 0, 0)]);
        assert!(matches!(
            v[0],
            NsEvent::Mouse {
                x: 0,
                dx: -64000,
                ..
            }
        ));
    }
}
