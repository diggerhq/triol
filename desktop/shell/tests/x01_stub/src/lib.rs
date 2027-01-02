//! Test stand-in for X01 window management (ticket X03).
//!
//! X01 (PR #68) composites Wayland surfaces but has no window-management hooks
//! yet (toplevel list with app ids, raise/activate, close, client-exit
//! events). Until it has, this stub plays the compositor and three tiny apps
//! behind [`WindowHost`]. It is the ground truth for app lifecycles. It
//! writes `T0 START` when an app starts and `T0 EXIT` when one ends, no
//! matter what the shell believes.
//!
//! It also holds [`run`], the replay loop shared by the guest harness and
//! the host simulation.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use tirol_bootscreen::Canvas;
use tirol_shell::apps::{AppId, CATALOG};
use tirol_shell::host::{Command, DirEntry, HostError, HostEvent, Launch, Window, WindowHost};
use tirol_shell::input::Event;
use tirol_shell::layout::Rect;
use tirol_shell::records::{self, Sink};
use tirol_shell::shell::{Step, SHELL_LAUNCH};
use tirol_shell::{draw, Shell};

/// Record lines shared by the shell and the host, in the order written.
#[derive(Clone, Default)]
pub struct Records(pub Rc<RefCell<Vec<String>>>);

impl Sink for Records {
    fn line(&mut self, s: &str) {
        self.0.borrow_mut().push(String::from(s));
    }
}

impl Records {
    pub fn take(&self) -> Vec<String> {
        core::mem::take(&mut *self.0.borrow_mut())
    }
}

pub const MAX_APPS: usize = 6;
pub const WIN_W: usize = 360;
pub const WIN_H: usize = 260;

/// Cascade slot `n` (the n-th app launched): the grader keeps a copy.
pub fn window_rect(slot: usize) -> Rect {
    Rect {
        x: 96 + 40 * slot,
        y: 60 + 36 * slot,
        w: WIN_W,
        h: WIN_H,
    }
}

struct App {
    launch: Launch,
    app: AppId,
    slot: usize,
    docs: u32,
    quitting: bool,
}

pub struct StubHost {
    work: Rect,
    apps: Vec<App>,
    /// Bottom to top.
    stack: Vec<Launch>,
    events: Vec<HostEvent>,
    next_launch: Launch,
    launches: usize,
    out: Records,
}

impl StubHost {
    pub fn new(out: Records) -> Self {
        StubHost {
            work: tirol_shell::launcher::Launcher::default().work_area(),
            apps: Vec::new(),
            stack: Vec::new(),
            events: Vec::new(),
            next_launch: SHELL_LAUNCH + 1,
            launches: 0,
            out,
        }
    }

    /// Live apps and live windows (for `T0 CLEAN`).
    pub fn live(&self) -> (usize, usize) {
        (self.apps.len(), self.stack.len())
    }
}

impl WindowHost for StubHost {
    fn work_area_changed(&mut self, area: Rect) {
        self.work = area;
    }
    fn launch(&mut self, app: AppId) -> Result<Launch, HostError> {
        if self.apps.len() >= MAX_APPS {
            return Err(HostError::Full);
        }
        let launch = self.next_launch;
        self.next_launch += 1;
        let slot = self.launches % MAX_APPS;
        self.launches += 1;
        self.apps.push(App {
            launch,
            app,
            slot,
            docs: 0,
            quitting: false,
        });
        self.stack.push(launch);
        self.out.line(&format!("T0 START {launch}"));
        // Each app writes its own name to stdout once it is up: the grader's
        // launch-to-app map comes from the apps, not from the shell.
        let hello = format!("app={}\n", CATALOG[app].name);
        records::data(&mut self.out, launch, 1, hello.as_bytes());
        // TALLY announces itself, which exercises the notifications area.
        if CATALOG[app].name == "TALLY" {
            self.events.push(HostEvent::Notify {
                launch,
                text: String::from("READY"),
            });
        }
        Ok(launch)
    }

    fn activate(&mut self, launch: Launch) {
        if let Some(i) = self.stack.iter().position(|l| *l == launch) {
            self.stack.remove(i);
            self.stack.push(launch);
        }
    }

    fn close(&mut self, launch: Launch) {
        if let Some(a) = self.apps.iter_mut().find(|a| a.launch == launch) {
            a.quitting = true;
        }
    }

    fn command(&mut self, launch: Launch, cmd: Command) {
        if let Some(a) = self.apps.iter_mut().find(|a| a.launch == launch) {
            match cmd {
                Command::New => a.docs += 1,
            }
        }
    }

    fn poll(&mut self) -> Option<HostEvent> {
        // Apps asked to close exit now, in launch order.
        while let Some(i) = self.apps.iter().position(|a| a.quitting) {
            let a = self.apps.remove(i);
            self.stack.retain(|l| *l != a.launch);
            self.out.line(&format!("T0 EXIT {} 0", a.launch));
            self.events.push(HostEvent::Exited {
                launch: a.launch,
                status: 0,
            });
        }
        if self.events.is_empty() {
            None
        } else {
            Some(self.events.remove(0))
        }
    }

    fn windows(&self) -> Vec<Window> {
        self.stack
            .iter()
            .filter_map(|l| self.apps.iter().find(|a| a.launch == *l))
            .map(|a| Window {
                launch: a.launch,
                app: a.app,
                rect: {
                    let mut r = window_rect(a.slot);
                    r.x = r.x - tirol_shell::layout::RAIL_W + self.work.x;
                    r
                },
            })
            .collect()
    }

    fn paint_body(&self, launch: Launch, cv: &mut Canvas<'_>, b: Rect) {
        let Some(a) = self.apps.iter().find(|a| a.launch == launch) else {
            return;
        };
        let info = &CATALOG[a.app];
        let (bg, ink) = match info.name {
            "NOTES" => (0x00F4_F1E8, 0x001B_2430),
            "SKETCH" => (0x0022_303C, 0x00F4_F1E8),
            _ => (0x00E8_EEF4, 0x001B_2430),
        };
        cv.fill(b, bg);
        match info.name {
            "NOTES" => {
                for y in (b.y + 40..b.y + b.h).step_by(20) {
                    cv.fill(
                        Rect {
                            x: b.x + 12,
                            y,
                            w: b.w - 24,
                            h: 1,
                        },
                        0x00D9_D2C0,
                    );
                }
            }
            "SKETCH" => {
                for (i, c) in [0x00E0_7A5F, 0x00F2_C14E, 0x005F_B3A1].iter().enumerate() {
                    cv.fill(
                        Rect {
                            x: b.x + 40 + i * 90,
                            y: b.y + 80 + i * 30,
                            w: 70,
                            h: 70,
                        },
                        *c,
                    );
                }
            }
            _ => {
                for k in 0..12 {
                    cv.fill(
                        Rect {
                            x: b.x + 24 + (k % 4) * 80,
                            y: b.y + 60 + (k / 4) * 50,
                            w: 64,
                            h: 36,
                        },
                        0x00C4_D3E2,
                    );
                }
            }
        }
        cv.text(
            b.x + 12,
            b.y + 12,
            1,
            &format!("{} #{}", info.name, a.launch),
            ink,
        );
        cv.text(b.x + 12, b.y + 24, 1, &format!("DOCS {}", a.docs), ink);
    }

    fn read_dir(&self, path: &str) -> Option<Vec<DirEntry>> {
        let e = |n: &str, dir: bool| DirEntry {
            name: String::from(n),
            dir,
        };
        Some(match path {
            "/" => alloc::vec![e("USERS", true)],
            "/USERS" => alloc::vec![e("TIROL", true)],
            "/USERS/TIROL" => alloc::vec![
                e("DOCUMENTS", true),
                e("PICTURES", true),
                e("README.TXT", false)
            ],
            "/USERS/TIROL/DOCUMENTS" => alloc::vec![e("NOTES.TXT", false), e("PLAN.TXT", false)],
            "/USERS/TIROL/PICTURES" => alloc::vec![e("PEAK.IMG", false)],
            _ => return None,
        })
    }
}

/// Replays `events`. Records go to `out`; `flush` is called after every
/// event; `frame` gets a full render at each checkpoint, after its record is
/// flushed. Ends with `T0 EXIT 1 0`, `T0 CLEAN <apps> <windows>` (deltas
/// against the empty prelaunch desktop) and `T0 END`.
pub fn run(
    events: &[Event],
    challenge: &[u8; 16],
    px: &mut [u32],
    out: &Records,
    mut flush: impl FnMut(Vec<String>),
    mut frame: impl FnMut(u16, &[u32]),
) {
    let mut sink = out.clone();
    let mut host = StubHost::new(out.clone());
    let mut shell = Shell::new();
    sink.line("T0 START 1");
    records::data(&mut sink, SHELL_LAUNCH, 1, challenge);
    flush(out.take());
    for ev in events {
        let step = shell.step(&mut host, *ev, &mut sink);
        // Render before the checkpoint record leaves: a guest runner takes
        // its screendump when it reads that record.
        if matches!(step, Step::Checkpoint(_) | Step::Redraw) {
            let mut cv = Canvas::new(
                px,
                tirol_shell::layout::WIDTH,
                tirol_shell::layout::HEIGHT,
                tirol_shell::layout::WIDTH,
            )
            .expect("framebuffer size");
            draw::render(&shell, &host, &mut cv);
        }
        flush(out.take());
        match step {
            Step::Checkpoint(id) => frame(id, px),
            Step::End => break,
            Step::Redraw | Step::Continue => {}
        }
    }
    let (apps, wins) = host.live();
    sink.line(&format!("T0 EXIT {SHELL_LAUNCH} 0"));
    sink.line(&format!("T0 CLEAN {apps} {wins}"));
    sink.line("T0 END");
    flush(out.take());
}
