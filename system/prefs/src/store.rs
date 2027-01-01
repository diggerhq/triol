//! The daemon core: the authoritative copy of every domain a client touched.
//!
//! Rules (each has a test; the stress test in `tests/stress.rs` covers the merge):
//! - Writes are key-level and applied in arrival order; each bumps the domain's
//!   generation. A client never replaces a whole domain.
//! - `sync` reads the file; if it changed behind the daemon's back (another writer,
//!   a restored backup), the file becomes the base and every key written since the last
//!   flush is laid over it, so no acknowledged write is lost. Then, if anything is
//!   unflushed, the domain is written atomically. A failed write keeps every key dirty.
//! - A file the daemon cannot read as `bplist00` is never overwritten: the domain
//!   reports `Unsupported` (XML) or `Corrupt` until the file is fixed.
//! - Any-user domains are writable only by a daemon started as the system instance.
//! - Managed (forced) preferences are off: nothing under `/Library/Managed Preferences`
//!   is read, and no value is ever reported forced.
use crate::domain::{Domain, User};
use crate::fs::Fs;
use crate::plist::{self, Value};
use crate::proto::Status;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Default)]
struct Entry {
    dict: BTreeMap<String, Value>,
    gen: u64,
    /// Keys written (or removed) since the last successful flush.
    dirty: BTreeSet<String>,
    /// The file's bytes as the daemon last read or wrote them (`None`: no file).
    disk: Option<Vec<u8>>,
    /// `encode(dict)`, kept while `dict` is unchanged (reads are chunked).
    encoded: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Observer {
    domain: Domain,
    port: u32,
    /// A generation this observer has not been told about yet.
    owed: Option<u64>,
}

/// A notification the server must send: `port` (a send right the daemon holds),
/// the domain and its generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub port: u32,
    pub domain: Domain,
    pub gen: u64,
}

/// Most observer registrations the daemon keeps (each holds a send right).
pub const MAX_OBSERVERS: usize = 16;

pub struct Prefs<F: Fs> {
    pub fs: F,
    home: String,
    host_uuid: String,
    system: bool,
    entries: BTreeMap<Domain, Entry>,
    observers: Vec<Observer>,
}

fn decode_file(bytes: &[u8]) -> Result<BTreeMap<String, Value>, Status> {
    match plist::decode(bytes) {
        Ok(Value::Dict(d)) => Ok(d),
        Ok(_) => Err(Status::Corrupt),
        Err(plist::Error::Limit) => Err(Status::TooLarge),
        Err(plist::Error::NotBinary | plist::Error::Unsupported(_)) => Err(Status::Unsupported),
        Err(_) => Err(Status::Corrupt),
    }
}

impl<F: Fs> Prefs<F> {
    /// A per-user daemon for `home` on the host `host_uuid`; `system` allows writes to
    /// any-user domains (the root instance).
    pub fn new(fs: F, home: &str, host_uuid: &str, system: bool) -> Self {
        Prefs {
            fs,
            home: String::from(home),
            host_uuid: String::from(host_uuid),
            system,
            entries: BTreeMap::new(),
            observers: Vec::new(),
        }
    }

    pub fn path(&self, d: &Domain) -> String {
        d.path(&self.home, &self.host_uuid)
    }

    fn entry(&mut self, d: &Domain) -> Result<&mut Entry, Status> {
        crate::domain::check_app(&d.app).map_err(|_| Status::BadArguments)?;
        if !self.entries.contains_key(d) {
            if self.entries.len() >= 256 {
                return Err(Status::TooMany);
            }
            let path = self.path(d);
            let disk = self.fs.read(&path).map_err(|_| Status::Io)?;
            let dict = match &disk {
                None => BTreeMap::new(),
                Some(b) => decode_file(b)?,
            };
            self.entries.insert(
                d.clone(),
                Entry {
                    dict,
                    gen: 1,
                    disk,
                    ..Entry::default()
                },
            );
        }
        Ok(self.entries.get_mut(d).unwrap())
    }

    fn changed(&mut self, d: &Domain, gen: u64) {
        for o in self.observers.iter_mut().filter(|o| o.domain == *d) {
            o.owed = Some(gen);
        }
    }

    /// The domain's generation and its `bplist00` encoding.
    pub fn snapshot(&mut self, d: &Domain) -> Result<(u64, &[u8]), Status> {
        let e = self.entry(d)?;
        if e.encoded.is_none() {
            e.encoded = Some(plist::encode(&Value::Dict(e.dict.clone())));
        }
        Ok((e.gen, e.encoded.as_deref().unwrap()))
    }

    /// Set (`Some`) or remove (`None`) one key. Returns the new generation.
    pub fn set(&mut self, d: &Domain, key: &str, v: Option<Value>) -> Result<u64, Status> {
        if d.user == User::Any && !self.system {
            return Err(Status::NotPrivileged);
        }
        let e = self.entry(d)?;
        if !e.dirty.contains(key) && e.dirty.len() >= 4096 {
            return Err(Status::TooMany);
        }
        let mut next = e.dict.clone();
        match v {
            Some(v) => {
                next.insert(String::from(key), v);
            }
            None => {
                next.remove(key);
            }
        }
        // Never acknowledge a dictionary that clients cannot read back.
        let encoded = plist::encode(&Value::Dict(next.clone()));
        decode_file(&encoded)?;
        e.dict = next;
        e.dirty.insert(String::from(key));
        e.encoded = Some(encoded);
        e.gen += 1;
        let gen = e.gen;
        self.changed(d, gen);
        Ok(gen)
    }

    /// Merge with the file and flush. Returns the generation after the merge.
    pub fn sync(&mut self, d: &Domain) -> Result<u64, Status> {
        let path = self.path(d);
        self.entry(d)?;
        let now = self.fs.read(&path).map_err(|_| Status::Io)?;
        let e = self.entries.get_mut(d).unwrap();
        if now != e.disk {
            // Changed behind our back: the file is the base, our unflushed keys win.
            let mut base = match &now {
                None => BTreeMap::new(),
                Some(b) => decode_file(b)?,
            };
            for k in &e.dirty {
                match e.dict.get(k) {
                    Some(v) => {
                        base.insert(k.clone(), v.clone());
                    }
                    None => {
                        base.remove(k);
                    }
                }
            }
            let encoded = plist::encode(&Value::Dict(base.clone()));
            decode_file(&encoded)?;
            e.disk = now;
            if base != e.dict {
                e.dict = base;
                e.encoded = Some(encoded);
                e.gen += 1;
                let gen = e.gen;
                self.changed(d, gen);
            }
        }
        let e = self.entries.get_mut(d).unwrap();
        if !e.dirty.is_empty() {
            if d.user == User::Any && !self.system {
                return Err(Status::NotPrivileged);
            }
            let bytes = plist::encode(&Value::Dict(e.dict.clone()));
            self.fs.replace(&path, &bytes).map_err(|_| Status::Io)?;
            e.disk = Some(bytes);
            e.dirty.clear();
        }
        Ok(e.gen)
    }

    /// Register `port` (a send right now owned by the daemon) for changes to `d`.
    /// Returns `Ok(false)` when the same port already observes `d`: the caller must
    /// then drop the duplicate user reference.
    pub fn observe(&mut self, d: &Domain, port: u32) -> Result<bool, Status> {
        if self
            .observers
            .iter()
            .any(|o| o.domain == *d && o.port == port)
        {
            return Ok(false);
        }
        if self.observers.len() >= MAX_OBSERVERS {
            return Err(Status::TooMany);
        }
        self.entry(d)?;
        self.observers.push(Observer {
            domain: d.clone(),
            port,
            owed: None,
        });
        Ok(true)
    }

    /// Notifications owed, oldest registration first. The server reports each back
    /// with `delivered` or `dead`; one that could not be queued stays owed.
    pub fn pending(&self) -> Vec<Notice> {
        self.observers
            .iter()
            .filter_map(|o| {
                o.owed.map(|gen| Notice {
                    port: o.port,
                    domain: o.domain.clone(),
                    gen,
                })
            })
            .collect()
    }

    pub fn delivered(&mut self, n: &Notice) {
        for o in self.observers.iter_mut() {
            if o.port == n.port && o.domain == n.domain && o.owed == Some(n.gen) {
                o.owed = None;
            }
        }
    }

    /// The observer's port is dead: forget every registration on it. Returns how many
    /// were dropped (each held one user reference on the name).
    pub fn dead(&mut self, port: u32) -> usize {
        let before = self.observers.len();
        self.observers.retain(|o| o.port != port);
        before - self.observers.len()
    }

    /// Every observer port (one entry per registration), for shutdown.
    pub fn observer_ports(&self) -> Vec<u32> {
        self.observers.iter().map(|o| o.port).collect()
    }

    pub fn observers(&self) -> usize {
        self.observers.len()
    }

    /// Unflushed keys of `d` (tests and diagnostics).
    pub fn dirty(&self, d: &Domain) -> usize {
        self.entries.get(d).map_or(0, |e| e.dirty.len())
    }

    pub fn gen(&self, d: &Domain) -> Option<u64> {
        self.entries.get(d).map(|e| e.gen)
    }
}
