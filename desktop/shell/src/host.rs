//! What the shell needs from the compositor and app launcher.
//!
//! This is the X03 side of the X01 boundary. X01 (PR #68) has a Wayland
//! server and a scene, but no window-management hooks yet: no toplevel list
//! with app ids, no raise or activate, no close request and no client-exit
//! notice. Until those land, `tests/x01_stub` implements this trait. Every
//! method maps onto a Wayland concept so a real adapter stays thin:
//!
//! | method | Wayland / X01 equivalent |
//! |---|---|
//! | `launch` | spawn a client; its xdg_toplevel carries `app_id` |
//! | `activate` | raise in X01's stack + `xdg_toplevel.configure(activated)` |
//! | `close` | `xdg_toplevel.close` event |
//! | `command` | a Tirol protocol request (X02 global menu) |
//! | `poll` | client destroyed / toplevel unmapped; app notification request |
//! | `windows`, `paint_body` | X01 view rects and composition |

use alloc::string::String;
use alloc::vec::Vec;

use crate::apps::AppId;
use crate::layout::Rect;
use tirol_bootscreen::Canvas;

/// A launch sequence number (the `n` in `T0 START n`). The shell is launch 1.
pub type Launch = u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEvent {
    /// The app's process ended and its windows are gone.
    Exited { launch: Launch, status: i32 },
    /// The app asked the shell to show a notification.
    Notify { launch: Launch, text: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub launch: Launch,
    pub app: AppId,
    /// Outer rectangle, title bar included.
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub dir: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostError {
    /// No room for another app (the stub's fixed limit).
    Full,
}

pub trait WindowHost {
    /// Reflow against the persistent work area. Overlay reveals never resize it.
    fn work_area_changed(&mut self, area: Rect);
    /// Starts an app. The host records `T0 START <launch>`.
    fn launch(&mut self, app: AppId) -> Result<Launch, HostError>;
    /// Raises the app's window and gives it keyboard focus.
    fn activate(&mut self, launch: Launch);
    /// Asks the app to quit. The app exits on its own time; the shell
    /// learns of it only through [`HostEvent::Exited`].
    fn close(&mut self, launch: Launch);
    fn command(&mut self, launch: Launch, cmd: Command);
    /// Lets apps run, then returns the next event, if any.
    fn poll(&mut self) -> Option<HostEvent>;
    /// Live windows, bottom to top.
    fn windows(&self) -> Vec<Window>;
    /// Draws the client area of `launch`'s window into `body`.
    fn paint_body(&self, launch: Launch, cv: &mut Canvas<'_>, body: Rect);
    /// Lists a directory of the guest's file tree.
    fn read_dir(&self, path: &str) -> Option<Vec<DirEntry>>;
}
