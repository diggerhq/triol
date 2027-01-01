//! Test-only stand-ins. Not product code.
//!
//! - `Bus` stands in for Y03 distnoted (PR #245): named posts with opaque
//!   info bytes, delivered in order to whoever takes that name.
//! - `Shell` stands in for the X03 shell banner (PR #199). X03's
//!   `HostEvent::Notify { launch, text }` has no actions and no click-back,
//!   so the stub adds action buttons and activation replies.
//! - `Serial` collects T0 v0 records as a guest run would print them.

use std::collections::VecDeque;
use u20::wire::{self, Banner, Msg};
use u20::{Delegate, Outbox, Response, T0Sink};

#[derive(Default)]
pub struct Bus {
    q: VecDeque<(String, Vec<u8>)>,
}

impl Bus {
    pub fn post(&mut self, name: &str, info: &[u8]) {
        self.q.push_back((name.to_string(), info.to_vec()));
    }
    /// Takes the next post for `name`, leaving the others queued.
    pub fn take(&mut self, name: &str) -> Option<Vec<u8>> {
        let i = self.q.iter().position(|(n, _)| n == name)?;
        self.q.remove(i).map(|(_, b)| b)
    }
    pub fn is_empty(&self) -> bool {
        self.q.is_empty()
    }
}

/// The app side posts banners to the shell's name.
pub struct AppOut<'a>(pub &'a mut Bus);

impl Outbox for AppOut<'_> {
    fn send(&mut self, msg: &[u8]) {
        self.0.post(wire::TO_SHELL, msg);
    }
}

#[derive(Default)]
pub struct Shell {
    pub banners: Vec<Banner>,
    pub withdrawn: Vec<u64>,
    pub rejected: usize,
}

impl Shell {
    /// Drains banner traffic from the bus.
    pub fn sync(&mut self, bus: &mut Bus) {
        while let Some(b) = bus.take(wire::TO_SHELL) {
            match Msg::decode(&b) {
                Ok(Msg::Show(x)) => {
                    self.banners
                        .retain(|o| (o.launch, o.key) != (x.launch, x.key));
                    self.banners.push(x);
                }
                Ok(Msg::Withdraw { launch, key }) => {
                    self.banners.retain(|o| (o.launch, o.key) != (launch, key));
                    self.withdrawn.push(key);
                }
                _ => self.rejected += 1,
            }
        }
    }
    pub fn find(&self, title: &str) -> Option<&Banner> {
        self.banners.iter().find(|b| b.title == title)
    }
    /// A line describing a banner, as the shell would print it.
    pub fn describe(b: &Banner) -> String {
        let ids: Vec<&str> = b.actions.iter().map(|a| a.id.as_str()).collect();
        format!(
            "banner launch={} key={} title={} actions={}\n",
            b.launch,
            b.key,
            b.title,
            ids.join(",")
        )
    }
    /// Click an action button (`Some(id)`) or the banner body (`None`).
    pub fn click(&mut self, bus: &mut Bus, launch: u32, key: u64, action: Option<&str>) {
        self.banners.retain(|o| (o.launch, o.key) != (launch, key));
        let m = Msg::Activate {
            launch,
            key,
            action: action.unwrap_or("").to_string(),
        };
        bus.post(wire::TO_APP, &m.encode());
    }
    pub fn close(&mut self, bus: &mut Bus, launch: u32, key: u64) {
        self.banners.retain(|o| (o.launch, o.key) != (launch, key));
        bus.post(wire::TO_APP, &Msg::Dismiss { launch, key }.encode());
    }
}

#[derive(Default)]
pub struct Recorder {
    pub present: u32,
    pub asked: Vec<String>,
    pub got: Vec<Response>,
}

impl Delegate for Recorder {
    fn will_present(&mut self, n: &u20::Notification) -> u32 {
        self.asked.push(n.request.id.clone());
        self.present
    }
    fn did_receive(&mut self, r: &Response) {
        self.got.push(r.clone());
    }
}

#[derive(Default)]
pub struct Serial {
    pub lines: Vec<String>,
}

impl Serial {
    pub fn data(&mut self, launch: u32, payload: &str) {
        let hex: String = payload.bytes().map(|b| format!("{b:02x}")).collect();
        self.lines.push(format!("T0 DATA {launch} 1 {hex}"));
    }
    pub fn save(&self, name: &str) {
        if let Ok(dir) = std::env::var("U20_OUT") {
            let mut s = self.lines.join("\n");
            s.push('\n');
            std::fs::write(format!("{dir}/{name}"), s).unwrap();
        }
    }
}

impl T0Sink for Serial {
    fn line(&mut self, line: &str) {
        self.lines.push(line.to_string());
    }
}
