//! Multitouch trackpad (virtio-multitouch, evdev type-B slots) -> gestures.
//!
//! One finger moves the pointer. Two fingers: once the centroid or the finger distance has
//! moved THRESHOLD centipoints from where the second finger landed, the gesture locks to
//! scrolling (centroid moved more) or magnification (distance changed more). Scrolling emits
//! precise scrollWheel events with phase began / changed / ended and natural direction;
//! magnification emits magnify events (relative change of finger distance, 1/10000). Lifting
//! below two fingers ends the gesture; the remaining finger moves nothing until all lift.
//! Not yet: momentum scrolling, rotation, smart zoom, three-finger gestures, tap to click.
use crate::evdev::*;
use crate::nsevent::*;
use crate::pointer::{Pointer, SCREEN_H, SCREEN_W};
use crate::{AbsRange, Output};

pub const SLOTS: usize = 10;
pub const THRESHOLD: i32 = 800;

#[derive(Clone, Copy)]
struct Slot {
    id: i32,
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Idle,
    /// One finger tracking (its id and last position).
    One(i32, i32, i32),
    /// Two fingers down, gesture not chosen: start centroid and distance.
    Pending(i32, i32, i32),
    /// Scrolling; last centroid.
    Scroll(i32, i32),
    /// Magnifying; last distance.
    Magnify(i32),
    /// Gesture over, waiting for all fingers to lift.
    Lifting,
}

pub struct Touch {
    slots: [Slot; SLOTS],
    cur: usize,
    state: State,
    rx: AbsRange,
    ry: AbsRange,
}

impl Touch {
    pub const fn new(rx: AbsRange, ry: AbsRange) -> Self {
        Self {
            slots: [Slot { id: -1, x: 0, y: 0 }; SLOTS],
            cur: 0,
            state: State::Idle,
            rx,
            ry,
        }
    }

    pub fn set_ranges(&mut self, rx: AbsRange, ry: AbsRange) {
        self.rx = rx;
        self.ry = ry;
    }

    pub fn feed(&mut self, ev: Event, p: &mut Pointer, flags: u64, out: &mut dyn FnMut(Output)) {
        match (ev.kind, ev.code) {
            (EV_ABS, ABS_MT_SLOT) => {
                if (0..SLOTS as i32).contains(&ev.value) {
                    self.cur = ev.value as usize;
                } else {
                    out(Output::Unsupported(ev.kind, ev.code));
                }
            }
            (EV_ABS, ABS_MT_TRACKING_ID) => self.slots[self.cur].id = ev.value,
            (EV_ABS, ABS_MT_POSITION_X) => {
                self.slots[self.cur].x = self.rx.scale(ev.value, SCREEN_W)
            }
            (EV_ABS, ABS_MT_POSITION_Y) => {
                self.slots[self.cur].y = self.ry.scale(ev.value, SCREEN_H)
            }
            // Single-touch emulation axes and BTN_TOUCH duplicate the slots.
            (EV_ABS, ABS_X | ABS_Y) | (EV_KEY, BTN_TOUCH) | (EV_MSC, _) => {}
            (EV_SYN, _) => self.frame(p, flags, out),
            _ => out(Output::Unsupported(ev.kind, ev.code)),
        }
    }

    fn frame(&mut self, p: &mut Pointer, flags: u64, out: &mut dyn FnMut(Output)) {
        let mut active = self.slots.iter().filter(|s| s.id >= 0);
        let n = active.clone().count();
        let (x, y) = p.location();
        let scroll = |dx, dy, phase| {
            Output::Event(NsEvent::Scroll {
                x,
                y,
                dx,
                dy,
                precise: true,
                phase,
                flags,
            })
        };
        let magnify = |m, phase| {
            Output::Event(NsEvent::Magnify {
                x,
                y,
                m,
                phase,
                flags,
            })
        };
        if n != 2 {
            match self.state {
                State::Scroll(..) => out(scroll(0, 0, PHASE_ENDED)),
                State::Magnify(_) => out(magnify(0, PHASE_ENDED)),
                _ => {}
            }
            self.state = match (n, self.state) {
                (0, _) => State::Idle,
                (1, State::Idle) | (1, State::One(..)) => {
                    let s = active.next().copied().unwrap();
                    if let State::One(id, lx, ly) = self.state {
                        if id == s.id && (s.x, s.y) != (lx, ly) {
                            p.move_by(s.x - lx, s.y - ly, flags, out);
                        }
                    }
                    State::One(s.id, s.x, s.y)
                }
                _ => State::Lifting,
            };
            return;
        }
        let a = *active.next().unwrap();
        let b = *active.next().unwrap();
        let (cx, cy) = ((a.x + b.x) / 2, (a.y + b.y) / 2);
        let d = isqrt(sq(a.x - b.x) + sq(a.y - b.y)).max(1);
        self.state = match self.state {
            State::Idle | State::One(..) => State::Pending(cx, cy, d),
            State::Pending(x0, y0, d0) => {
                let mv = (cx - x0).abs() + (cy - y0).abs();
                let pz = (d - d0).abs();
                if mv.max(pz) < THRESHOLD {
                    State::Pending(x0, y0, d0)
                } else if mv >= pz {
                    out(scroll(cx - x0, cy - y0, PHASE_BEGAN));
                    State::Scroll(cx, cy)
                } else {
                    out(magnify(ratio(d, d0), PHASE_BEGAN));
                    State::Magnify(d)
                }
            }
            State::Scroll(lx, ly) => {
                if (cx, cy) != (lx, ly) {
                    out(scroll(cx - lx, cy - ly, PHASE_CHANGED));
                }
                State::Scroll(cx, cy)
            }
            State::Magnify(ld) => {
                if d != ld {
                    out(magnify(ratio(d, ld), PHASE_CHANGED));
                }
                State::Magnify(d)
            }
            State::Lifting => State::Lifting,
        };
    }
}

fn sq(v: i32) -> i64 {
    (v as i64) * (v as i64)
}

fn ratio(d: i32, from: i32) -> i32 {
    ((d as i64 - from as i64) * 10_000 / from as i64) as i32
}

/// Floor of the square root.
pub fn isqrt(v: i64) -> i32 {
    if v <= 0 {
        return 0;
    }
    let mut x = v;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + v / x) / 2;
    }
    x as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: u16, code: u16, value: i32) -> Event {
        Event { kind, code, value }
    }

    fn frame(t: &mut Touch, p: &mut Pointer, fingers: &[(i32, i32, i32, i32)]) -> Vec<NsEvent> {
        let mut v = vec![];
        let mut sink = |o| match o {
            Output::Event(e) => v.push(e),
            o => panic!("{o:?}"),
        };
        for &(slot, id, x, y) in fingers {
            t.feed(ev(EV_ABS, ABS_MT_SLOT, slot), p, 0x100, &mut sink);
            t.feed(ev(EV_ABS, ABS_MT_TRACKING_ID, id), p, 0x100, &mut sink);
            if id >= 0 {
                t.feed(ev(EV_ABS, ABS_MT_POSITION_X, x), p, 0x100, &mut sink);
                t.feed(ev(EV_ABS, ABS_MT_POSITION_Y, y), p, 0x100, &mut sink);
            }
        }
        t.feed(ev(EV_SYN, 0, 0), p, 0x100, &mut sink);
        v
    }

    #[test]
    fn two_finger_scroll() {
        let mut t = Touch::new(AbsRange::QEMU, AbsRange::QEMU);
        let mut p = Pointer::new();
        assert!(frame(
            &mut t,
            &mut p,
            &[(0, 1, 10000, 16000), (1, 2, 14000, 16000)]
        )
        .is_empty());
        // Both fingers up by 1024 raw = 25.00 points: began with the whole delta.
        let v = frame(
            &mut t,
            &mut p,
            &[(0, 1, 10000, 14976), (1, 2, 14000, 14976)],
        );
        assert!(matches!(
            v[..],
            [NsEvent::Scroll {
                dx: 0,
                dy: -2500,
                precise: true,
                phase: PHASE_BEGAN,
                ..
            }]
        ));
        let v = frame(
            &mut t,
            &mut p,
            &[(0, 1, 10000, 14000), (1, 2, 14000, 14000)],
        );
        assert!(matches!(
            v[..],
            [NsEvent::Scroll {
                phase: PHASE_CHANGED,
                ..
            }]
        ));
        let v = frame(&mut t, &mut p, &[(0, -1, 0, 0), (1, -1, 0, 0)]);
        assert!(matches!(
            v[..],
            [NsEvent::Scroll {
                dx: 0,
                dy: 0,
                phase: PHASE_ENDED,
                ..
            }]
        ));
    }

    #[test]
    fn pinch_magnifies() {
        let mut t = Touch::new(AbsRange::QEMU, AbsRange::QEMU);
        let mut p = Pointer::new();
        frame(
            &mut t,
            &mut p,
            &[(0, 1, 12000, 16000), (1, 2, 20000, 16000)],
        );
        let v = frame(
            &mut t,
            &mut p,
            &[(0, 1, 10000, 16000), (1, 2, 22000, 16000)],
        );
        assert!(
            matches!(
                v[..],
                [NsEvent::Magnify {
                    m: 5000,
                    phase: PHASE_BEGAN,
                    ..
                }]
            ),
            "{v:?}"
        );
    }

    #[test]
    fn one_finger_moves_pointer() {
        let mut t = Touch::new(AbsRange::QEMU, AbsRange::QEMU);
        let mut p = Pointer::new();
        assert!(frame(&mut t, &mut p, &[(0, 7, 1000, 1000)]).is_empty());
        let v = frame(&mut t, &mut p, &[(0, 7, 2000, 1000)]);
        assert!(matches!(
            v[..],
            [NsEvent::Mouse {
                kind: MOUSE_MOVED,
                ..
            }]
        ));
    }

    #[test]
    fn isqrt_floor() {
        assert_eq!(
            (isqrt(0), isqrt(15), isqrt(16), isqrt(1 << 40)),
            (0, 3, 4, 1 << 20)
        );
    }
}
