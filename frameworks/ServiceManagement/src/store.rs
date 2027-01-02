//! Versioned registration store (the role macOS gives its background task database).
//!
//! One file, ASCII, LF line endings:
//!
//! ```text
//! tirol-sm v=0
//! R <uid> <kind> <approved> <run_at_load> <owner> <name> <label> <program> <nargs> <arg>...
//! ```
//!
//! `kind` is `main`, `login`, `agent`, `daemon` or `legacy`; `approved` and `run_at_load`
//! are `0` or `1`. Every string field is lower-case hex of its UTF-8 bytes (`-` for empty),
//! so no field can contain a separator. A malformed file is an error, never partly read.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

pub const HEADER: &str = "tirol-sm v=0";
pub const MAX_RECORDS: usize = 256;
pub const MAX_FIELD: usize = 1024;
pub const MAX_ARGS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    MainApp,
    LoginItem,
    Agent,
    Daemon,
    /// Registered through `SMLoginItemSetEnabled`.
    Legacy,
}

impl Kind {
    pub fn tag(self) -> &'static str {
        match self {
            Kind::MainApp => "main",
            Kind::LoginItem => "login",
            Kind::Agent => "agent",
            Kind::Daemon => "daemon",
            Kind::Legacy => "legacy",
        }
    }
    fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "main" => Kind::MainApp,
            "login" => Kind::LoginItem,
            "agent" => Kind::Agent,
            "daemon" => Kind::Daemon,
            "legacy" => Kind::Legacy,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub uid: u32,
    pub kind: Kind,
    /// Daemons wait for approval; everything else is approved at registration.
    pub approved: bool,
    pub run_at_load: bool,
    /// Bundle identifier of the registering app.
    pub owner: String,
    /// Login item identifier or plist name; empty for the main app.
    pub name: String,
    pub label: String,
    pub program: String,
    pub arguments: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreError {
    Corrupt,
    Full,
}

pub fn encode(records: &[Record]) -> Result<Vec<u8>, StoreError> {
    if records.len() > MAX_RECORDS {
        return Err(StoreError::Full);
    }
    let mut s = String::new();
    s.push_str(HEADER);
    s.push('\n');
    for r in records {
        if r.arguments.len() > MAX_ARGS {
            return Err(StoreError::Full);
        }
        let _ = write!(
            s,
            "R {} {} {} {}",
            r.uid,
            r.kind.tag(),
            r.approved as u8,
            r.run_at_load as u8
        );
        for f in [&r.owner, &r.name, &r.label, &r.program] {
            push_hex(&mut s, f)?;
        }
        let _ = write!(s, " {}", r.arguments.len());
        for a in &r.arguments {
            push_hex(&mut s, a)?;
        }
        s.push('\n');
    }
    Ok(s.into_bytes())
}

fn push_hex(s: &mut String, f: &str) -> Result<(), StoreError> {
    if f.len() > MAX_FIELD {
        return Err(StoreError::Full);
    }
    s.push(' ');
    if f.is_empty() {
        s.push('-');
    }
    for b in f.bytes() {
        let _ = write!(s, "{:02x}", b);
    }
    Ok(())
}

fn unhex(t: &str) -> Option<String> {
    if t == "-" {
        return Some(String::new());
    }
    if t.is_empty() || !t.len().is_multiple_of(2) || t.len() > 2 * MAX_FIELD {
        return None;
    }
    let mut out = Vec::with_capacity(t.len() / 2);
    for pair in t.as_bytes().chunks(2) {
        let hi = hex_digit(pair[0])?;
        let lo = hex_digit(pair[1])?;
        out.push(hi << 4 | lo);
    }
    String::from_utf8(out).ok()
}

fn hex_digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

fn flag(t: &str) -> Option<bool> {
    match t {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

fn decimal(t: &str) -> Option<u32> {
    if t.is_empty() || t.len() > 10 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if t.len() > 1 && t.starts_with('0') {
        return None;
    }
    t.parse().ok()
}

pub fn decode(bytes: &[u8]) -> Result<Vec<Record>, StoreError> {
    let text = core::str::from_utf8(bytes).map_err(|_| StoreError::Corrupt)?;
    let body = text.strip_suffix('\n').ok_or(StoreError::Corrupt)?;
    let mut lines = body.split('\n');
    if lines.next() != Some(HEADER) {
        return Err(StoreError::Corrupt);
    }
    let mut out = Vec::new();
    for line in lines {
        if out.len() == MAX_RECORDS {
            return Err(StoreError::Full);
        }
        out.push(record(line).ok_or(StoreError::Corrupt)?);
    }
    Ok(out)
}

fn record(line: &str) -> Option<Record> {
    let t: Vec<&str> = line.split(' ').collect();
    if t.len() < 10 || t[0] != "R" {
        return None;
    }
    let nargs = decimal(t[9])? as usize;
    if nargs > MAX_ARGS || t.len() != 10 + nargs {
        return None;
    }
    let r = Record {
        uid: decimal(t[1])?,
        kind: Kind::parse(t[2])?,
        approved: flag(t[3])?,
        run_at_load: flag(t[4])?,
        owner: unhex(t[5])?,
        name: unhex(t[6])?,
        label: unhex(t[7])?,
        program: unhex(t[8])?,
        arguments: t[10..]
            .iter()
            .map(|a| unhex(a))
            .collect::<Option<Vec<_>>>()?,
    };
    if r.owner.is_empty() || r.label.is_empty() || r.program.is_empty() {
        return None;
    }
    Some(r)
}
