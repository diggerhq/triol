//! The client half, linked into CoreFoundation (R03): what `CFPreferences*` calls.
//!
//! Semantics (Apple's CFPreferences reference): a write is visible to the writing
//! process at once; `CFPreferencesAppSynchronize` / `CFPreferencesSynchronize` flush
//! pending changes to permanent storage and read the latest values, which is when a
//! process is guaranteed to see another process's writes. Here a write goes to the
//! daemon immediately and updates the local cache; synchronize
//! asks the daemon to flush and refetches every cached domain whose generation moved.
//! A NOTICE on the observer port also refetches the domain.
use crate::domain::{Domain, Host, User, ANY_APPLICATION};
use crate::plist::{self, Value};
use crate::proto::*;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use tirol_mig::codec::Request;
use tirol_mig::port::{release, Mach};
use tirol_mig::wire::*;

struct Cached {
    gen: u64,
    dict: BTreeMap<String, Value>,
}

pub struct Client {
    svc: u32,
    reply: u32,
    notify: u32,
    cache: BTreeMap<Domain, Cached>,
}

/// How many times a chunked read restarts when the domain changes under it.
const READ_RETRIES: usize = 4;

impl Client {
    /// `svc`: a send right to the daemon (from `bootstrap_look_up`); `reply`: a receive
    /// right for replies.
    pub fn new(svc: u32, reply: u32) -> Client {
        Client {
            svc,
            reply,
            notify: PORT_NULL,
            cache: BTreeMap::new(),
        }
    }

    fn rpc<M: Mach>(&self, m: &mut M, id: i32, body: Vec<u8>) -> Result<Vec<u8>, Status> {
        let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
        let len = tirol_mig::codec::request(&mut buf, self.svc, self.reply, id, &body);
        let kr = m.msg(
            &mut buf,
            SEND_MSG | RCV_MSG,
            len as u32,
            (MAX_MSG + TRAILER_SIZE) as u32,
            self.reply,
            0,
        );
        if kr != MSG_SUCCESS {
            return Err(Status::Transport(kr));
        }
        let r = Request::parse(&buf);
        let rights = r.rights();
        if !r.ok || r.complex || r.reply.held() || r.id != id.wrapping_add(REPLY_ID_DELTA) {
            release(m, rights.as_slice());
            return Err(Status::Transport(MIG_REPLY_MISMATCH as u32));
        }
        let mut rd = R::new(r.body);
        let code = if rd.ndr() { rd.u32() } else { None };
        match code.map(|c| Status::from_code(c as i32)) {
            Some(Status::Ok) => Ok(Vec::from(rd.take(r.body.len() - 12).unwrap_or(&[]))),
            Some(s) => Err(s),
            None => Err(Status::Transport(MIG_TYPE_ERROR as u32)),
        }
    }

    /// Fetch the whole domain from the daemon into the cache.
    fn fetch<M: Mach>(&mut self, m: &mut M, d: &Domain) -> Result<(), Status> {
        'restart: for _ in 0..READ_RETRIES {
            let mut bytes = Vec::new();
            let mut first_gen = None;
            loop {
                let mut w = W::ndr();
                w.domain(d).u32(bytes.len() as u32);
                let out = self.rpc(m, READ, w.finish(0).ok_or(Status::TooLarge)?)?;
                let mut r = R::new(&out);
                let (Some(gen), Some(total), Some(n)) = (r.u64(), r.u32(), r.u32()) else {
                    return Err(Status::Transport(MIG_TYPE_ERROR as u32));
                };
                if total as usize > plist::MAX_BYTES
                    || n == 0
                    || n as usize > CHUNK
                    || bytes.len() + n as usize > total as usize
                {
                    return Err(Status::Transport(MIG_TYPE_ERROR as u32));
                }
                let chunk = r.take(n as usize).ok_or(Status::Transport(0))?;
                if *first_gen.get_or_insert(gen) != gen {
                    continue 'restart;
                }
                bytes.extend_from_slice(chunk);
                if bytes.len() == total as usize {
                    break;
                }
            }
            let dict = match plist::decode(&bytes) {
                Ok(Value::Dict(dd)) => dd,
                _ => return Err(Status::Corrupt),
            };
            self.cache.insert(
                d.clone(),
                Cached {
                    gen: first_gen.unwrap_or(0),
                    dict,
                },
            );
            return Ok(());
        }
        Err(Status::TooLarge)
    }

    fn cached<M: Mach>(&mut self, m: &mut M, d: &Domain) -> Result<&Cached, Status> {
        if !self.cache.contains_key(d) {
            self.fetch(m, d)?;
        }
        Ok(&self.cache[d])
    }

    /// `CFPreferencesCopyValue(key, app, user, host)`: one domain only.
    pub fn copy_value<M: Mach>(
        &mut self,
        m: &mut M,
        key: &str,
        d: &Domain,
    ) -> Result<Option<Value>, Status> {
        Ok(self.cached(m, d)?.dict.get(key).cloned())
    }

    /// `CFPreferencesCopyAppValue(key, app)`: the search list, first match wins.
    pub fn copy_app_value<M: Mach>(
        &mut self,
        m: &mut M,
        key: &str,
        app: &str,
    ) -> Result<Option<Value>, Status> {
        for d in Domain::search_list(app) {
            if let Some(v) = self.copy_value(m, key, &d)? {
                return Ok(Some(v));
            }
        }
        Ok(None)
    }

    /// `CFPreferencesSetValue(key, value, app, user, host)`; `None` removes the key.
    pub fn set_value<M: Mach>(
        &mut self,
        m: &mut M,
        key: &str,
        v: Option<&Value>,
        d: &Domain,
    ) -> Result<(), Status> {
        if key.is_empty() || key.len() > MAX_KEY {
            return Err(Status::TooLarge);
        }
        let raw = v.map(plist::encode).unwrap_or_default();
        if raw.len() > MAX_MSG {
            return Err(Status::TooLarge);
        }
        let mut w = W::ndr();
        w.domain(d)
            .key(key)
            .u8(v.is_some() as u8)
            .u16(raw.len() as u16)
            .bytes(&raw);
        let out = self.rpc(m, SET, w.finish(0).ok_or(Status::TooLarge)?)?;
        let gen = R::new(&out).u64().ok_or(Status::Transport(0))?;
        // Our own write is visible at once. The cache is current only if nobody else
        // wrote since we fetched; otherwise the next synchronize refetches.
        if let Some(c) = self.cache.get_mut(d) {
            match v {
                Some(v) => {
                    c.dict.insert(String::from(key), v.clone());
                }
                None => {
                    c.dict.remove(key);
                }
            }
            if gen == c.gen + 1 {
                c.gen = gen;
            }
        }
        Ok(())
    }

    /// `CFPreferencesSetAppValue(key, value, app)`: current user, any host.
    pub fn set_app_value<M: Mach>(
        &mut self,
        m: &mut M,
        key: &str,
        v: Option<&Value>,
        app: &str,
    ) -> Result<(), Status> {
        let d = Domain::new(app, User::Current, Host::Any).map_err(|_| Status::BadArguments)?;
        self.set_value(m, key, v, &d)
    }

    /// `CFPreferencesSynchronize(app, user, host)`: flush `d`, then refetch it if it
    /// moved. Errors leave the cache as it was.
    pub fn synchronize<M: Mach>(&mut self, m: &mut M, d: &Domain) -> Result<(), Status> {
        let mut w = W::ndr();
        w.domain(d);
        let out = self.rpc(m, SYNC, w.finish(0).ok_or(Status::TooLarge)?)?;
        let gen = R::new(&out).u64().ok_or(Status::Transport(0))?;
        if self.cache.get(d).map(|c| c.gen) != Some(gen) {
            self.fetch(m, d)?;
        }
        Ok(())
    }

    /// `CFPreferencesAppSynchronize(app)`: synchronize the application's current-user
    /// domains, then refresh every cached domain in its search list.
    pub fn app_synchronize<M: Mach>(&mut self, m: &mut M, app: &str) -> Result<(), Status> {
        for d in Domain::search_list(app) {
            let own = d.user == User::Current && (d.app == app || app == ANY_APPLICATION);
            if own || self.cache.contains_key(&d) {
                self.synchronize(m, &d)?;
            }
        }
        Ok(())
    }

    /// Ask for NOTICEs about `d` on this client's notify port (made on first use).
    pub fn observe<M: Mach>(&mut self, m: &mut M, d: &Domain) -> Result<(), Status> {
        if self.notify == PORT_NULL {
            self.notify = m.reply_port();
            if self.notify == PORT_NULL {
                return Err(Status::TooMany);
            }
        }
        let mut w = W::ndr();
        w.domain(d);
        let body = w.finish(4 + DESC_SIZE).ok_or(Status::TooLarge)?;
        let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
        let size = HEADER_SIZE + 4 + DESC_SIZE + body.len();
        let words = [
            u32::from(COPY_SEND) | (u32::from(MAKE_SEND_ONCE) << 8) | BITS_COMPLEX,
            size as u32,
            self.svc,
            self.reply,
            PORT_NULL,
            OBSERVE as u32,
            1,
            self.notify,
            0,
            (u32::from(MAKE_SEND) << 16) | (u32::from(DESC_PORT) << 24),
        ];
        for (i, w) in words.iter().enumerate() {
            buf[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        buf[HEADER_SIZE + 4 + DESC_SIZE..size].copy_from_slice(&body);
        let kr = m.msg(
            &mut buf,
            SEND_MSG | RCV_MSG,
            size as u32,
            (MAX_MSG + TRAILER_SIZE) as u32,
            self.reply,
            0,
        );
        if kr != MSG_SUCCESS {
            return Err(Status::Transport(kr));
        }
        let r = Request::parse(&buf);
        if !r.ok || r.complex || r.id != OBSERVE + REPLY_ID_DELTA {
            release(m, r.rights().as_slice());
            return Err(Status::Transport(MIG_REPLY_MISMATCH as u32));
        }
        let mut rd = R::new(r.body);
        match (rd.ndr(), rd.u32()) {
            (true, Some(0)) => Ok(()),
            (true, Some(c)) => Err(Status::from_code(c as i32)),
            _ => Err(Status::Transport(MIG_TYPE_ERROR as u32)),
        }
    }

    /// Drain queued NOTICEs without blocking; refetch each named cached domain whose
    /// generation differs. Returns the domains that changed.
    pub fn poll<M: Mach>(&mut self, m: &mut M) -> Result<Vec<Domain>, Status> {
        let mut changed: Vec<Domain> = Vec::new();
        if self.notify == PORT_NULL {
            return Ok(changed);
        }
        loop {
            let mut buf = [0u8; MAX_MSG + TRAILER_SIZE];
            let kr = m.msg(
                &mut buf,
                RCV_MSG | RCV_TIMEOUT,
                0,
                (MAX_MSG + TRAILER_SIZE) as u32,
                self.notify,
                0,
            );
            if kr == RCV_TIMED_OUT {
                break;
            }
            if kr != MSG_SUCCESS {
                return Err(Status::Transport(kr));
            }
            let r = Request::parse(&buf);
            let rights = r.rights();
            let mut rd = R::new(r.body);
            let parsed =
                (r.ok && !r.complex && r.id == NOTICE && rd.ndr()).then(|| (rd.u64(), rd.domain()));
            release(m, rights.as_slice());
            let Some((Some(gen), Some(d))) = parsed else {
                continue;
            };
            if self.cache.get(&d).is_none_or(|c| c.gen < gen) {
                self.fetch(m, &d)?;
                if !changed.contains(&d) {
                    changed.push(d);
                }
            }
        }
        Ok(changed)
    }

    /// Drop the notify port (the daemon sees a dead name on its next notice).
    pub fn close<M: Mach>(self, m: &mut M) {
        if self.notify != PORT_NULL {
            m.mod_refs(self.notify, RIGHT_RECEIVE, -1);
        }
    }
}
