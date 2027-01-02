//! Shell state and input handling.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::apps::{Action, AppId, Kind, CATALOG, MENUS};
use crate::host::{Command, DirEntry, HostEvent, Launch, WindowHost};
use crate::input::{Event, Key};
use crate::launcher::Launcher;
use crate::layout::*;
use crate::records::{self, Line, Sink};

/// The shell's own launch number in the T0 record stream.
pub const SHELL_LAUNCH: Launch = 1;
pub const HOME: &str = "/USERS/TIROL";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub app: AppId,
    pub text: String,
}

/// What the harness does after one input event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    Redraw,
    /// A checkpoint record was written; the harness takes a frame now.
    Checkpoint(u16),
    End,
}

pub struct Shell {
    launcher: Launcher,
    /// Apps the shell believes are running, in launch order.
    pub running: Vec<(AppId, Launch)>,
    /// Focus order, most recent first. `mru[0]` has focus.
    pub mru: Vec<Launch>,
    super_down: bool,
    /// Index into `mru` while the switcher is open.
    pub switcher: Option<usize>,
    /// Index into `MENUS` of the open dropdown.
    pub menu: Option<usize>,
    /// The file panel's current directory while it is open.
    pub files: Option<String>,
    pub notes: Vec<Note>,
    pub unread: usize,
    pub toast: bool,
    pub center: bool,
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

/// x of menu title `i` (0 is the app chip) for a focused app named `name`,
/// and the title's width.
pub fn menu_title(name: &str, i: usize) -> (usize, usize) {
    let chip_w = name.len() * 6 + 2 * CHIP_PAD;
    if i == 0 {
        return (CHIP_X, chip_w);
    }
    (CHIP_X + chip_w + MENU_GAP + (i - 1) * MENU_W, MENU_W)
}

pub fn drop_item(name: &str, menu: usize, k: usize) -> Rect {
    let (x, _) = menu_title(name, menu);
    Rect {
        x,
        y: BAR_H + k * DROP_ITEM_H,
        w: DROP_W,
        h: DROP_ITEM_H,
    }
}

pub fn parent(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(i) => String::from(&path[..i]),
    }
}

impl Shell {
    pub fn new() -> Self {
        Shell {
            launcher: Launcher::default(),
            running: Vec::new(),
            mru: Vec::new(),
            super_down: false,
            switcher: None,
            menu: None,
            files: None,
            notes: Vec::new(),
            unread: 0,
            toast: false,
            center: false,
        }
    }

    pub fn app_of(&self, launch: Launch) -> Option<AppId> {
        self.running
            .iter()
            .find(|(_, l)| *l == launch)
            .map(|(a, _)| *a)
    }

    pub fn instance(&self, app: AppId) -> Option<Launch> {
        self.running
            .iter()
            .find(|(a, _)| *a == app)
            .map(|(_, l)| *l)
    }

    pub fn focused(&self) -> Option<(AppId, Launch)> {
        let l = *self.mru.first()?;
        Some((self.app_of(l)?, l))
    }

    fn focus(&mut self, host: &mut dyn WindowHost, launch: Launch) {
        self.mru.retain(|l| *l != launch);
        self.mru.insert(0, launch);
        host.activate(launch);
    }

    /// Takes host events: exits and notifications.
    pub fn sync(&mut self, host: &mut dyn WindowHost) {
        while let Some(ev) = host.poll() {
            match ev {
                HostEvent::Exited { launch, .. } => {
                    if cfg!(feature = "stale-running") {
                        // Negative control: the exit is dropped on the floor.
                        continue;
                    }
                    let had_focus = self.mru.first() == Some(&launch);
                    self.running.retain(|(_, l)| *l != launch);
                    self.mru.retain(|l| *l != launch);
                    if let Some(s) = self.switcher {
                        if self.mru.is_empty() {
                            self.switcher = None;
                        } else {
                            self.switcher = Some(s % self.mru.len());
                        }
                    }
                    if had_focus {
                        self.menu = None;
                        if let Some(&next) = self.mru.first() {
                            host.activate(next);
                        }
                    }
                }
                HostEvent::Notify { launch, text } => {
                    if let Some(app) = self.app_of(launch) {
                        self.notes.push(Note { app, text });
                        self.unread += 1;
                        self.toast = true;
                    }
                }
            }
        }
    }

    pub(crate) fn with_launcher(launcher: Launcher) -> Self {
        Self {
            launcher,
            ..Self::new()
        }
    }
    pub fn launcher(&self) -> Launcher {
        self.launcher
    }

    pub fn step(&mut self, host: &mut dyn WindowHost, ev: Event, out: &mut dyn Sink) -> Step {
        let step = match ev {
            Event::AutoHide(on) => {
                if self.launcher.set_auto_hide(on) {
                    host.work_area_changed(self.launcher.work_area());
                    Step::Redraw
                } else {
                    Step::Continue
                }
            }
            Event::Motion { x, y } => {
                if self.launcher.motion(x.into(), y.into()) {
                    Step::Redraw
                } else {
                    Step::Continue
                }
            }
            Event::Click { x, y } => {
                self.toast = false;
                if usize::from(x) >= RAIL_W || usize::from(y) < BAR_H {
                    self.launcher.motion(x.into(), y.into());
                }
                self.click(host, x as usize, y as usize, out);
                Step::Redraw
            }
            Event::KeyDown(k) => {
                self.toast = false;
                self.key_down(host, k);
                Step::Continue
            }
            Event::KeyUp(k) => {
                if k == Key::Super {
                    self.super_down = false;
                    if let Some(sel) = self.switcher.take() {
                        if let Some(&l) = self.mru.get(sel) {
                            self.focus(host, l);
                        }
                    }
                }
                Step::Continue
            }
            Event::Checkpoint(id) => {
                self.sync(host);
                self.checkpoint(id, out);
                return Step::Checkpoint(id);
            }
            Event::End => return Step::End,
        };
        self.sync(host);
        step
    }

    fn key_down(&mut self, host: &mut dyn WindowHost, k: Key) {
        match k {
            Key::Super => self.super_down = true,
            Key::Tab if self.super_down && !self.mru.is_empty() => {
                let n = self.mru.len();
                self.switcher = Some(match self.switcher {
                    None => 1 % n,
                    Some(s) => (s + 1) % n,
                });
            }
            Key::Q if self.super_down => {
                if let Some((_, l)) = self.focused() {
                    host.close(l);
                }
            }
            Key::N if self.super_down => {
                if let Some((_, l)) = self.focused() {
                    host.command(l, Command::New);
                }
            }
            Key::Esc => {
                self.menu = None;
                self.files = None;
                self.center = false;
                self.switcher = None;
            }
            // Keys without a shell binding would go to the focused app; the
            // stub apps take no typing yet.
            _ => {}
        }
    }

    fn click(&mut self, host: &mut dyn WindowHost, x: usize, y: usize, out: &mut dyn Sink) {
        let focused = self.focused();
        // An open dropdown takes the click first.
        if let (Some(m), Some((app, launch))) = (self.menu.take(), focused) {
            let name = CATALOG[app].name;
            for (k, (_, action)) in MENUS[m].items.iter().enumerate() {
                if contains(drop_item(name, m, k), x, y) {
                    match action {
                        Action::Quit => host.close(launch),
                        Action::New => host.command(launch, Command::New),
                        Action::Unsupported(what) => records::unsupported(out, SHELL_LAUNCH, what),
                    }
                    return;
                }
            }
            if y >= BAR_H {
                return;
            }
        }
        if y < BAR_H {
            if contains(BELL, x, y) {
                self.center = !self.center;
                self.unread = 0;
                return;
            }
            if let Some((app, _)) = focused {
                for i in 0..MENUS.len() {
                    let (mx, mw) = menu_title(CATALOG[app].name, i);
                    if x >= mx && x < mx + mw {
                        self.menu = Some(i);
                        return;
                    }
                }
            }
            return;
        }
        if self.launcher.captures(x, y) {
            if let Some(i) = self.launcher.tile(x, y) {
                match CATALOG[i].kind {
                    Kind::App => match self.instance(i) {
                        Some(l) => self.focus(host, l),
                        None => match host.launch(i) {
                            Ok(l) => {
                                self.running.push((i, l));
                                self.focus(host, l);
                            }
                            Err(_) => records::unsupported(out, SHELL_LAUNCH, "launch_full"),
                        },
                    },
                    Kind::Files => {
                        self.files = match self.files {
                            Some(_) => None,
                            None => Some(String::from(HOME)),
                        }
                    }
                    Kind::Unimplemented(what) => records::unsupported(out, SHELL_LAUNCH, what),
                }
            }
            return;
        }
        if self.center && contains(CENTER, x, y) {
            return;
        }
        if let Some(path) = self.files.clone() {
            if contains(FILES, x, y) {
                let rows = self.file_rows(host, &path);
                for (i, row) in rows.iter().enumerate() {
                    if contains(files_row(i), x, y) {
                        if row.name == ".." {
                            self.files = Some(parent(&path));
                        } else if row.dir {
                            let mut p = path.clone();
                            if !p.ends_with('/') {
                                p.push('/');
                            }
                            p.push_str(&row.name);
                            self.files = Some(p);
                        } else {
                            records::unsupported(out, SHELL_LAUNCH, "files_open");
                        }
                    }
                }
                return;
            }
        }
        // Click to focus: the topmost window under the pointer.
        let wins = host.windows();
        if let Some(w) = wins.iter().rev().find(|w| contains(w.rect, x, y)) {
            if self.app_of(w.launch).is_some() {
                self.focus(host, w.launch);
            }
        }
    }

    /// The rows the file panel shows: `..` unless at `/`, then the entries.
    pub fn file_rows(&self, host: &dyn WindowHost, path: &str) -> Vec<DirEntry> {
        let mut rows = Vec::new();
        if path != "/" {
            rows.push(DirEntry {
                name: String::from(".."),
                dir: true,
            });
        }
        rows.extend(host.read_dir(path).unwrap_or_default());
        rows
    }

    fn label(&self, launch: Launch) -> (&'static str, Launch) {
        (self.app_of(launch).map_or("?", |a| CATALOG[a].name), launch)
    }

    /// The checkpoint state line (one line, ASCII):
    /// `X03 CK <id> focus=<APP:n|-> running=<APP:n,..|-> switcher=<APP|->
    /// menu=<TITLE|-> files=<PATH|-> unread=<n> notes=<n> center=<0|1>`.
    pub fn state_line(&self, id: u16) -> Line {
        let mut l = Line::default();
        let _ = write!(l, "X03 CK {id} focus=");
        match self.mru.first() {
            Some(&f) => {
                let (n, f) = self.label(f);
                let _ = write!(l, "{n}:{f}");
            }
            None => {
                let _ = l.write_str("-");
            }
        }
        let _ = l.write_str(" running=");
        if self.running.is_empty() {
            let _ = l.write_str("-");
        }
        for (i, (a, n)) in self.running.iter().enumerate() {
            let sep = if i == 0 { "" } else { "," };
            let _ = write!(l, "{sep}{}:{n}", CATALOG[*a].name);
        }
        let _ = l.write_str(" switcher=");
        match self.switcher.and_then(|s| self.mru.get(s)) {
            Some(&s) => {
                let _ = l.write_str(self.label(s).0);
            }
            None => {
                let _ = l.write_str("-");
            }
        }
        let _ = l.write_str(" menu=");
        match (self.menu, self.focused()) {
            (Some(m), Some((app, _))) => {
                let _ = l.write_str(MENUS[m].title.unwrap_or(CATALOG[app].name));
            }
            _ => {
                let _ = l.write_str("-");
            }
        }
        let _ = writeln!(
            l,
            " files={} unread={} notes={} center={}",
            self.files.as_deref().unwrap_or("-"),
            self.unread,
            self.notes.len(),
            self.center as u8
        );
        l
    }

    fn checkpoint(&mut self, id: u16, out: &mut dyn Sink) {
        let l = self.state_line(id);
        if l.overflowed() {
            out.line("T0 PANIC checkpoint overflow");
            return;
        }
        records::data(out, SHELL_LAUNCH, 1, l.as_str().as_bytes());
    }
}
