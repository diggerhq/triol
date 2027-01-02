//! U20 UserNotifications core for Tirol.
//!
//! One `Center` per application launch models `UNUserNotificationCenter`:
//! authorization (granted by default on Tirol), pending and delivered
//! requests with time-interval triggers, categories with actions, and the
//! delegate callbacks `willPresentNotification` and
//! `didReceiveNotificationResponse`. Banners leave through an `Outbox` as v0
//! wire bytes (see `wire`) for the X03 shell, carried by Y03 distnoted; the
//! shell's replies come back through `Center::handle`.
//!
//! Time is explicit: callers pass `now_ms` and drive `tick`. Original code
//! written from public interface facts only.

use std::fmt;

/// `UNNotificationDefaultActionIdentifier` (public constant value).
pub const DEFAULT_ACTION: &str = "com.apple.UNNotificationDefaultActionIdentifier";
/// `UNNotificationDismissActionIdentifier` (public constant value).
pub const DISMISS_ACTION: &str = "com.apple.UNNotificationDismissActionIdentifier";

/// `UNAuthorizationOptions` bits used here.
pub mod auth {
    pub const BADGE: u32 = 1 << 0;
    pub const SOUND: u32 = 1 << 1;
    pub const ALERT: u32 = 1 << 2;
}

/// `UNNotificationPresentationOptions` bits used here.
pub mod present {
    pub const BADGE: u32 = 1 << 0;
    pub const SOUND: u32 = 1 << 1;
    pub const ALERT: u32 = 1 << 2;
    pub const LIST: u32 = 1 << 3;
    pub const BANNER: u32 = 1 << 4;
}

/// `UNNotificationActionOptions` bits.
pub mod action_opt {
    pub const AUTH_REQUIRED: u32 = 1 << 0;
    pub const DESTRUCTIVE: u32 = 1 << 1;
    pub const FOREGROUND: u32 = 1 << 2;
}

/// `UNNotificationCategoryOptions` bits used here.
pub mod category_opt {
    pub const CUSTOM_DISMISS: u32 = 1 << 0;
}

pub const MAX_PENDING: usize = 64;
pub const MAX_DELIVERED: usize = 64;
pub const MAX_CATEGORIES: usize = 64;
pub const MAX_ACTIONS: usize = 10;
pub const MAX_ID: usize = 256;
pub const MAX_TEXT: usize = 1024;
pub const MAX_USER_INFO: usize = 32;
/// A repeating time-interval trigger needs at least 60 seconds.
pub const MIN_REPEAT_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthStatus {
    NotDetermined = 0,
    Denied = 1,
    Authorized = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    EmptyId,
    TooLong,
    InvalidTrigger,
    TooMany,
    Overflow,
    Malformed,
    WrongLaunch,
    Stale,
    UnknownAction,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub id: String,
    pub title: String,
    pub options: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub id: String,
    pub actions: Vec<Action>,
    pub options: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub category: String,
    pub thread: String,
    pub user_info: Vec<(String, String)>,
    pub badge: Option<u32>,
    pub sound: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// A nil trigger: deliver at the next tick.
    Immediate,
    /// `UNTimeIntervalNotificationTrigger`.
    TimeInterval { interval_ms: u64, repeats: bool },
}

impl Trigger {
    pub fn interval(interval_ms: u64, repeats: bool) -> Result<Trigger, Error> {
        if interval_ms == 0 || (repeats && interval_ms < MIN_REPEAT_MS) {
            return Err(Error::InvalidTrigger);
        }
        Ok(Trigger::TimeInterval {
            interval_ms,
            repeats,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub content: Content,
    pub trigger: Trigger,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub request: Request,
    pub date_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub notification: Notification,
    pub action: String,
}

/// `UNNotificationSettings` subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub status: AuthStatus,
    pub options: u32,
}

/// `UNUserNotificationCenterDelegate`.
pub trait Delegate {
    /// Asked only while the app is in the foreground. The default presents
    /// nothing, as when no delegate is set.
    fn will_present(&mut self, _n: &Notification) -> u32 {
        0
    }
    fn did_receive(&mut self, r: &Response);
}

/// Where encoded banner messages go (Y03 distnoted to the X03 shell).
pub trait Outbox {
    fn send(&mut self, msg: &[u8]);
}

/// What handling a shell reply did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handled {
    /// The delegate got a response. `foreground` asks to activate the app.
    Responded { action: String, foreground: bool },
    /// A plain dismissal without `CUSTOM_DISMISS`: no callback.
    Dismissed,
}

struct Pending {
    req: Request,
    fire_at: u64,
    seq: u64,
}

struct Delivered {
    note: Notification,
    key: u64,
    shown: bool,
}

pub struct Center {
    launch: u32,
    foreground: bool,
    status: AuthStatus,
    options: u32,
    categories: Vec<Category>,
    pending: Vec<Pending>,
    delivered: Vec<Delivered>,
    seq: u64,
    next_key: u64,
}

fn check_id(id: &str) -> Result<(), Error> {
    if id.is_empty() {
        return Err(Error::EmptyId);
    }
    if id.len() > MAX_ID {
        return Err(Error::TooLong);
    }
    Ok(())
}

fn check_text(s: &str) -> Result<(), Error> {
    if s.len() > MAX_TEXT {
        return Err(Error::TooLong);
    }
    Ok(())
}

fn check_content(c: &Content) -> Result<(), Error> {
    for s in [&c.title, &c.subtitle, &c.body] {
        check_text(s)?;
    }
    for s in [&c.category, &c.thread] {
        if s.len() > MAX_ID {
            return Err(Error::TooLong);
        }
    }
    if c.user_info.len() > MAX_USER_INFO {
        return Err(Error::TooMany);
    }
    for (k, v) in &c.user_info {
        check_id(k)?;
        check_text(v)?;
    }
    Ok(())
}

impl Center {
    /// Tirol grants notifications by default: every option is allowed before
    /// and after `request_authorization`.
    pub fn new(launch: u32) -> Center {
        Center {
            launch,
            foreground: true,
            status: AuthStatus::Authorized,
            options: auth::BADGE | auth::SOUND | auth::ALERT,
            categories: Vec::new(),
            pending: Vec::new(),
            delivered: Vec::new(),
            seq: 0,
            next_key: 1,
        }
    }

    pub fn launch(&self) -> u32 {
        self.launch
    }

    pub fn set_foreground(&mut self, fg: bool) {
        self.foreground = fg;
    }

    /// `requestAuthorizationWithOptions:completionHandler:`. Returns
    /// `(granted, error)`; Tirol always grants.
    pub fn request_authorization(&mut self, options: u32) -> (bool, Option<Error>) {
        self.status = AuthStatus::Authorized;
        self.options |= options & (auth::BADGE | auth::SOUND | auth::ALERT);
        (true, None)
    }

    /// `getNotificationSettingsWithCompletionHandler:`.
    pub fn settings(&self) -> Settings {
        Settings {
            status: self.status,
            options: self.options,
        }
    }

    /// `setNotificationCategories:` replaces the whole set.
    pub fn set_categories(&mut self, cats: Vec<Category>) -> Result<(), Error> {
        if cats.len() > MAX_CATEGORIES {
            return Err(Error::TooMany);
        }
        for c in &cats {
            check_id(&c.id)?;
            if c.actions.len() > MAX_ACTIONS {
                return Err(Error::TooMany);
            }
            for a in &c.actions {
                check_id(&a.id)?;
                check_text(&a.title)?;
            }
        }
        let mut out: Vec<Category> = Vec::with_capacity(cats.len());
        for c in cats {
            // A set: a later category with the same id wins.
            out.retain(|o| o.id != c.id);
            out.push(c);
        }
        self.categories = out;
        Ok(())
    }

    pub fn categories(&self) -> &[Category] {
        &self.categories
    }

    fn category(&self, id: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.id == id)
    }

    /// `addNotificationRequest:withCompletionHandler:`. A request with an
    /// existing identifier replaces the pending one.
    pub fn add(&mut self, req: Request, now_ms: u64) -> Result<(), Error> {
        check_id(&req.id)?;
        check_content(&req.content)?;
        let fire_at = match req.trigger {
            Trigger::Immediate => now_ms,
            Trigger::TimeInterval {
                interval_ms,
                repeats,
            } => {
                Trigger::interval(interval_ms, repeats)?;
                now_ms.checked_add(interval_ms).ok_or(Error::Overflow)?
            }
        };
        let replacing = self.pending.iter().any(|p| p.req.id == req.id);
        if !replacing && self.pending.len() >= MAX_PENDING {
            return Err(Error::TooMany);
        }
        self.pending.retain(|p| p.req.id != req.id);
        self.seq += 1;
        self.pending.push(Pending {
            req,
            fire_at,
            seq: self.seq,
        });
        Ok(())
    }

    /// `getPendingNotificationRequestsWithCompletionHandler:`, in fire order.
    pub fn pending(&self) -> Vec<&Request> {
        let mut v: Vec<&Pending> = self.pending.iter().collect();
        v.sort_by_key(|p| (p.fire_at, p.seq));
        v.into_iter().map(|p| &p.req).collect()
    }

    pub fn remove_pending(&mut self, ids: &[&str]) {
        self.pending.retain(|p| !ids.contains(&p.req.id.as_str()));
    }

    pub fn remove_all_pending(&mut self) {
        self.pending.clear();
    }

    /// `getDeliveredNotificationsWithCompletionHandler:`, oldest first.
    pub fn delivered(&self) -> Vec<&Notification> {
        self.delivered.iter().map(|d| &d.note).collect()
    }

    pub fn remove_delivered(&mut self, ids: &[&str], out: &mut dyn Outbox) {
        let launch = self.launch;
        self.delivered.retain(|d| {
            let gone = ids.contains(&d.note.request.id.as_str());
            if gone && d.shown {
                out.send(&wire::Msg::Withdraw { launch, key: d.key }.encode());
            }
            !gone
        });
    }

    pub fn remove_all_delivered(&mut self, out: &mut dyn Outbox) {
        for d in self.delivered.drain(..) {
            if d.shown {
                out.send(
                    &wire::Msg::Withdraw {
                        launch: self.launch,
                        key: d.key,
                    }
                    .encode(),
                );
            }
        }
    }

    /// Fires every pending request due at or before `now_ms`, oldest first.
    /// Returns how many fired.
    pub fn tick(&mut self, now_ms: u64, d: &mut dyn Delegate, out: &mut dyn Outbox) -> usize {
        let mut fired = 0;
        loop {
            let due = self
                .pending
                .iter()
                .enumerate()
                .filter(|(_, p)| p.fire_at <= now_ms)
                .min_by_key(|(_, p)| (p.fire_at, p.seq))
                .map(|(i, _)| i);
            let Some(i) = due else { break };
            let p = &mut self.pending[i];
            let note = Notification {
                request: p.req.clone(),
                date_ms: p.fire_at,
            };
            match p.req.trigger {
                Trigger::TimeInterval {
                    interval_ms,
                    repeats: true,
                } => match p.fire_at.checked_add(interval_ms) {
                    Some(t) => p.fire_at = t,
                    None => {
                        self.pending.remove(i);
                    }
                },
                _ => {
                    self.pending.remove(i);
                }
            }
            self.deliver(note, d, out);
            fired += 1;
        }
        fired
    }

    fn deliver(&mut self, note: Notification, d: &mut dyn Delegate, out: &mut dyn Outbox) {
        let opts = if self.foreground {
            d.will_present(&note)
        } else {
            present::BANNER | present::LIST | present::SOUND | present::BADGE
        };
        let show =
            opts & (present::BANNER | present::ALERT) != 0 && self.options & auth::ALERT != 0;
        let keep = show || opts & present::LIST != 0;
        if !keep {
            return;
        }
        // Same identifier replaces the delivered notification and its banner.
        let id = note.request.id.clone();
        self.remove_delivered(&[id.as_str()], out);
        if self.delivered.len() >= MAX_DELIVERED {
            let old = self.delivered.remove(0);
            if old.shown {
                out.send(
                    &wire::Msg::Withdraw {
                        launch: self.launch,
                        key: old.key,
                    }
                    .encode(),
                );
            }
        }
        let key = self.next_key;
        self.next_key += 1;
        if show {
            let c = &note.request.content;
            let actions = self
                .category(&c.category)
                .map(|cat| {
                    cat.actions
                        .iter()
                        .map(|a| wire::BannerAction {
                            id: a.id.clone(),
                            title: a.title.clone(),
                            options: a.options,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let msg = wire::Msg::Show(wire::Banner {
                launch: self.launch,
                key,
                title: c.title.clone(),
                subtitle: c.subtitle.clone(),
                body: c.body.clone(),
                sound: c.sound && opts & present::SOUND != 0 && self.options & auth::SOUND != 0,
                actions,
            });
            out.send(&msg.encode());
        }
        self.delivered.push(Delivered {
            note,
            key,
            shown: show,
        });
    }

    /// Takes one shell reply (`Activate` or `Dismiss`) and calls the
    /// delegate. Activation removes the notification from the delivered list.
    pub fn handle(&mut self, bytes: &[u8], d: &mut dyn Delegate) -> Result<Handled, Error> {
        let msg = wire::Msg::decode(bytes)?;
        let (launch, key, action) = match msg {
            wire::Msg::Activate {
                launch,
                key,
                action,
            } => (launch, key, Some(action)),
            wire::Msg::Dismiss { launch, key } => (launch, key, None),
            _ => return Err(Error::Malformed),
        };
        if launch != self.launch {
            return Err(Error::WrongLaunch);
        }
        let i = self
            .delivered
            .iter()
            .position(|x| x.key == key)
            .ok_or(Error::Stale)?;
        let cat = self.category(&self.delivered[i].note.request.content.category);
        let (action, foreground) = match action {
            None => {
                if cat.is_none_or(|c| c.options & category_opt::CUSTOM_DISMISS == 0) {
                    self.delivered.remove(i);
                    return Ok(Handled::Dismissed);
                }
                (DISMISS_ACTION.to_string(), false)
            }
            Some(a) if a.is_empty() => (DEFAULT_ACTION.to_string(), true),
            Some(a) => {
                let act = cat
                    .and_then(|c| c.actions.iter().find(|x| x.id == a))
                    .ok_or(Error::UnknownAction)?;
                (a, act.options & action_opt::FOREGROUND != 0)
            }
        };
        let note = self.delivered.remove(i).note;
        let r = Response {
            notification: note,
            action: action.clone(),
        };
        d.did_receive(&r);
        Ok(Handled::Responded { action, foreground })
    }
}

/// Selectors and functions this slice implements. Anything else traps.
pub const IMPLEMENTED: &[&str] = &[
    "currentNotificationCenter",
    "requestAuthorizationWithOptions:completionHandler:",
    "getNotificationSettingsWithCompletionHandler:",
    "setNotificationCategories:",
    "getNotificationCategoriesWithCompletionHandler:",
    "addNotificationRequest:withCompletionHandler:",
    "getPendingNotificationRequestsWithCompletionHandler:",
    "removePendingNotificationRequestsWithIdentifiers:",
    "removeAllPendingNotificationRequests",
    "getDeliveredNotificationsWithCompletionHandler:",
    "removeDeliveredNotificationsWithIdentifiers:",
    "removeAllDeliveredNotifications",
    "setDelegate:",
    "delegate",
    "triggerWithTimeInterval:repeats:",
    "requestWithIdentifier:content:trigger:",
    "actionWithIdentifier:title:options:",
    "categoryWithIdentifier:actions:intentIdentifiers:options:",
];

/// The T0 `what` for an unimplemented symbol: `un_` plus the lower-cased
/// alphanumerics of the selector (colons become `_`), cut to 32 bytes.
pub fn unsupported_name(symbol: &str) -> String {
    let mut s = String::from("un_");
    for ch in symbol.chars() {
        if s.len() >= 32 {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
        } else if ch == ':' || ch == '_' {
            s.push('_');
        }
    }
    s
}

/// Where T0 records go (the guest serial boundary).
pub trait T0Sink {
    fn line(&mut self, line: &str);
}

/// Resolves a selector. Unimplemented ones emit
/// `T0 UNSUPPORTED <launch> un_<name>` and then panic: they never return.
pub fn resolve(launch: u32, symbol: &str, sink: &mut dyn T0Sink) -> usize {
    match IMPLEMENTED.iter().position(|s| *s == symbol) {
        Some(i) => i,
        None => unsupported(launch, symbol, sink),
    }
}

pub fn unsupported(launch: u32, symbol: &str, sink: &mut dyn T0Sink) -> ! {
    let what = unsupported_name(symbol);
    sink.line(&format!("T0 UNSUPPORTED {launch} {what}"));
    panic!("T0 UNSUPPORTED {launch} {what}");
}

/// Tirol v0 banner wire, original to this ticket. Little-endian.
///
/// ```text
/// u8 v=0, u8 kind, u32 launch, u64 key, then by kind:
///   1 Show:     str title, str subtitle, str body, u8 sound,
///               u8 n (<= MAX_ACTIONS), n x (str id, str title, u32 options)
///   2 Withdraw: nothing
///   3 Activate: str action (empty = default action)
///   4 Dismiss:  nothing
/// str = u16 length + UTF-8 bytes (<= MAX_TEXT). No trailing bytes.
/// ```
pub mod wire {
    use super::{Error, MAX_ACTIONS, MAX_TEXT};

    pub const VERSION: u8 = 0;
    /// distnoted names carrying the messages (Tirol v0).
    pub const TO_SHELL: &str = "org.tirol.un.banner";
    pub const TO_APP: &str = "org.tirol.un.response";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct BannerAction {
        pub id: String,
        pub title: String,
        pub options: u32,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Banner {
        pub launch: u32,
        pub key: u64,
        pub title: String,
        pub subtitle: String,
        pub body: String,
        pub sound: bool,
        pub actions: Vec<BannerAction>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Msg {
        Show(Banner),
        Withdraw {
            launch: u32,
            key: u64,
        },
        Activate {
            launch: u32,
            key: u64,
            action: String,
        },
        Dismiss {
            launch: u32,
            key: u64,
        },
    }

    fn put_str(b: &mut Vec<u8>, s: &str) {
        // Content is checked at the API boundary; cut defensively.
        let mut n = s.len().min(MAX_TEXT);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        b.extend_from_slice(&(n as u16).to_le_bytes());
        b.extend_from_slice(&s.as_bytes()[..n]);
    }

    impl Msg {
        pub fn encode(&self) -> Vec<u8> {
            let (kind, launch, key) = match self {
                Msg::Show(b) => (1u8, b.launch, b.key),
                Msg::Withdraw { launch, key } => (2, *launch, *key),
                Msg::Activate { launch, key, .. } => (3, *launch, *key),
                Msg::Dismiss { launch, key } => (4, *launch, *key),
            };
            let mut b = vec![VERSION, kind];
            b.extend_from_slice(&launch.to_le_bytes());
            b.extend_from_slice(&key.to_le_bytes());
            match self {
                Msg::Show(x) => {
                    put_str(&mut b, &x.title);
                    put_str(&mut b, &x.subtitle);
                    put_str(&mut b, &x.body);
                    b.push(u8::from(x.sound));
                    let n = x.actions.len().min(MAX_ACTIONS);
                    b.push(n as u8);
                    for a in &x.actions[..n] {
                        put_str(&mut b, &a.id);
                        put_str(&mut b, &a.title);
                        b.extend_from_slice(&a.options.to_le_bytes());
                    }
                }
                Msg::Activate { action, .. } => put_str(&mut b, action),
                _ => {}
            }
            b
        }

        pub fn decode(bytes: &[u8]) -> Result<Msg, Error> {
            let mut r = Reader { b: bytes, at: 0 };
            if r.u8()? != VERSION {
                return Err(Error::Malformed);
            }
            let kind = r.u8()?;
            let launch = u32::from_le_bytes(r.take(4)?.try_into().unwrap());
            let key = u64::from_le_bytes(r.take(8)?.try_into().unwrap());
            let m = match kind {
                1 => {
                    let title = r.str()?;
                    let subtitle = r.str()?;
                    let body = r.str()?;
                    let sound = match r.u8()? {
                        0 => false,
                        1 => true,
                        _ => return Err(Error::Malformed),
                    };
                    let n = r.u8()? as usize;
                    if n > MAX_ACTIONS {
                        return Err(Error::Malformed);
                    }
                    let mut actions = Vec::with_capacity(n);
                    for _ in 0..n {
                        let id = r.str()?;
                        let title = r.str()?;
                        let options = u32::from_le_bytes(r.take(4)?.try_into().unwrap());
                        actions.push(BannerAction { id, title, options });
                    }
                    Msg::Show(Banner {
                        launch,
                        key,
                        title,
                        subtitle,
                        body,
                        sound,
                        actions,
                    })
                }
                2 => Msg::Withdraw { launch, key },
                3 => Msg::Activate {
                    launch,
                    key,
                    action: r.str()?,
                },
                4 => Msg::Dismiss { launch, key },
                _ => return Err(Error::Malformed),
            };
            if r.at != bytes.len() {
                return Err(Error::Malformed);
            }
            Ok(m)
        }
    }

    struct Reader<'a> {
        b: &'a [u8],
        at: usize,
    }

    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
            let end = self.at.checked_add(n).ok_or(Error::Malformed)?;
            let s = self.b.get(self.at..end).ok_or(Error::Malformed)?;
            self.at = end;
            Ok(s)
        }
        fn u8(&mut self) -> Result<u8, Error> {
            Ok(self.take(1)?[0])
        }
        fn str(&mut self) -> Result<String, Error> {
            let n = u16::from_le_bytes(self.take(2)?.try_into().unwrap()) as usize;
            if n > MAX_TEXT {
                return Err(Error::Malformed);
            }
            let s = self.take(n)?;
            String::from_utf8(s.to_vec()).map_err(|_| Error::Malformed)
        }
    }
}
