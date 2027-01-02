//! Per-process code-signing state: exec-time evaluation, page checks on map, the policy
//! mode, and the kill decision.

use crate::blob::{find_signature, Error, Signature};
use crate::entitlements::{Der, Value, Xml};
use crate::flags::*;

/// How Tirol reacts to a signature problem. Ad-hoc signatures are accepted in every mode;
/// there is no trust chain and no notarization.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Evaluate and log; never change flags or behaviour.
    Record,
    /// Evaluate, log, clear `CS_VALID` on a bad page, keep running.
    Warn,
    /// Refuse unsigned or malformed executables; kill on a bad or unsigned executable page.
    Enforce,
}

/// Why a process was killed. Values pending a Mac capture are marked in the README.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KillReason {
    pub signal: u8,
    pub namespace: &'static str,
    pub code: u32,
    pub description: &'static str,
}

pub const SIGKILL: u8 = 9;

/// A tainted executable page (hash mismatch, or executable outside the signed range).
pub const KILL_INVALID_PAGE: KillReason = KillReason {
    signal: SIGKILL,
    namespace: "CODESIGNING",
    code: 2,
    description: "Invalid Page",
};

/// `CS_OPS_MARKINVALID` on a process with `CS_KILL`.
pub const KILL_MARKED_INVALID: KillReason = KillReason {
    signal: SIGKILL,
    namespace: "CODESIGNING",
    code: 1,
    description: "Taskgated Invalid Signature",
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// Exec of a file without a usable signature (the parse error, or `Unsigned`).
    NoSignature(Error),
    /// Code page `page` does not match its hash.
    BadPage {
        page: u32,
    },
    /// An executable mapping outside the signed code range (file offset).
    UnsignedExecPage {
        offset: u64,
    },
    /// csops marked the process invalid.
    MarkedInvalid,
    Killed(KillReason),
}

/// What the pager should do with a page after the check.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageVerdict {
    /// Hashes match (or the page is outside the signed range and not executable).
    Valid,
    /// Bad, but the mode lets it through.
    Tolerated,
    /// Kill the process; the fault must not complete.
    Kill(KillReason),
}

const EVENT_LOG: usize = 8;

/// Code-signing state of one process. Borrows the signature bytes the kernel keeps for
/// the process lifetime (and, in the host model, the file too).
#[derive(Clone, Debug)]
pub struct CsProcess<'s> {
    pub pid: i32,
    pub pidversion: i32,
    pub mode: Mode,
    flags: u32,
    sig: Option<Signature<'s>>,
    killed: Option<KillReason>,
    events: [Option<Event>; EVENT_LOG],
    n_events: usize,
    pub pages_checked: u64,
}

/// Exec refused (enforce mode only).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ExecDenied(pub Error);

/// Failure before publishing an eagerly verified main image.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoadError {
    Signature(ExecDenied),
    Page(KillReason),
}

/// `get-task-allow` from the DER blob if present, else the XML blob.
pub fn get_task_allow(sig: &Signature) -> bool {
    let v = if let Some(d) = sig.der_entitlements {
        Der::parse(d.payload())
            .ok()
            .and_then(|d| d.get("get-task-allow"))
    } else if let Some(x) = sig.entitlements {
        Xml::parse(x.payload())
            .ok()
            .and_then(|x| x.get("get-task-allow"))
    } else {
        None
    };
    v == Some(Value::Bool(true))
}

impl<'s> CsProcess<'s> {
    /// Eager signing preflight for an immutable main image. Require coverage up to
    /// LC_CODE_SIGNATURE, including its load command. CMS is opaque by policy.
    /// The caller still checks segment permissions and rechecks mutable frames on map.
    pub fn load_enforced(pid: i32, pidversion: i32, macho: &'s [u8]) -> Result<Self, LoadError> {
        let mut process =
            Self::exec(pid, pidversion, macho, Mode::Enforce).map_err(LoadError::Signature)?;
        let sig = process.signature().expect("enforce requires a signature");
        let limit = sig.cd.code_limit as usize;
        if limit != sig.range.offset as usize {
            return Err(LoadError::Signature(ExecDenied(Error::BadRange)));
        }
        match process.on_map(0, &macho[..limit], true) {
            PageVerdict::Valid => Ok(process),
            PageVerdict::Kill(reason) => Err(LoadError::Page(reason)),
            PageVerdict::Tolerated => unreachable!("enforce never tolerates a mismatch"),
        }
    }

    /// Require an intact signed image in every mode. Only subsequent pager
    /// events use the requested policy. This establishes integrity, not CMS
    /// identity, launch eligibility or authorization to grant privileges.
    pub fn load_verified(
        pid: i32,
        pidversion: i32,
        macho: &'s [u8],
        mode: Mode,
    ) -> Result<Self, LoadError> {
        let mut process = Self::load_enforced(pid, pidversion, macho)?;
        process.mode = mode;
        Ok(process)
    }

    /// Evaluates the executable at exec. `macho` is the thin arm64 image.
    pub fn exec(
        pid: i32,
        pidversion: i32,
        macho: &'s [u8],
        mode: Mode,
    ) -> Result<CsProcess<'s>, ExecDenied> {
        let mut p = CsProcess {
            pid,
            pidversion,
            mode,
            flags: 0,
            sig: None,
            killed: None,
            events: [None; EVENT_LOG],
            n_events: 0,
            pages_checked: 0,
        };
        match find_signature(macho).and_then(|r| Signature::parse(macho, r)) {
            Ok(sig) => {
                p.flags = CS_EXEC_DEFAULT | (sig.cd.flags & CS_ALLOWED_MACHO);
                if p.flags & CS_RUNTIME != 0 {
                    p.flags |= CS_RUNTIME_IMPLIES;
                }
                if get_task_allow(&sig) {
                    p.flags |= CS_GET_TASK_ALLOW;
                }
                p.sig = Some(sig);
            }
            Err(e) => {
                if mode == Mode::Enforce {
                    return Err(ExecDenied(e));
                }
                p.log(Event::NoSignature(e));
            }
        }
        Ok(p)
    }

    fn log(&mut self, e: Event) {
        if self.n_events < EVENT_LOG {
            self.events[self.n_events] = Some(e);
        }
        self.n_events += 1;
    }

    pub fn events(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.iter().flatten().copied()
    }

    /// Events logged, including any past the fixed-size log.
    pub fn event_count(&self) -> usize {
        self.n_events
    }

    pub fn flags(&self) -> u32 {
        self.flags
    }

    pub fn signature(&self) -> Option<&Signature<'s>> {
        self.sig.as_ref()
    }

    pub fn killed(&self) -> Option<KillReason> {
        self.killed
    }

    pub fn cdhash(&self) -> Option<[u8; 20]> {
        self.sig.as_ref().map(|s| s.cd.cdhash())
    }

    fn kill(&mut self, r: KillReason) -> PageVerdict {
        self.flags = (self.flags & !CS_VALID) | CS_KILLED;
        if self.killed.is_none() {
            self.killed = Some(r);
            self.log(Event::Killed(r));
        }
        PageVerdict::Kill(r)
    }

    /// A page failed: apply the mode.
    fn invalid(&mut self, ev: Event) -> PageVerdict {
        self.log(ev);
        match self.mode {
            Mode::Record => PageVerdict::Tolerated,
            Mode::Warn => {
                self.flags &= !CS_VALID;
                PageVerdict::Tolerated
            }
            Mode::Enforce => self.kill(KILL_INVALID_PAGE),
        }
    }

    /// Called by the pager before a file-backed page of the main executable becomes
    /// visible. `offset` is the file offset of `bytes`; it must be aligned to the signature
    /// page size and `bytes` must hold whole signature pages, except where it reaches the
    /// code limit or the end of the file. Pages past the code limit are checked only for
    /// being executable.
    pub fn on_map(&mut self, offset: u64, bytes: &[u8], executable: bool) -> PageVerdict {
        if let Some(r) = self.killed {
            return PageVerdict::Kill(r);
        }
        let end = offset + bytes.len() as u64;
        let Some(sig) = self.sig else {
            return if executable {
                self.invalid(Event::UnsignedExecPage { offset })
            } else {
                PageVerdict::Valid
            };
        };
        let cd = sig.cd;
        let ps = cd.page_size();
        if ps == 0 || offset % ps != 0 {
            return self.invalid(Event::UnsignedExecPage { offset });
        }
        let mut verdict = PageVerdict::Valid;
        let mut at = offset;
        while at < end {
            if at >= cd.code_limit {
                if executable {
                    return self.invalid(Event::UnsignedExecPage { offset: at });
                }
                break;
            }
            let page = (at / ps) as u32;
            let (s, e) = cd.page_range(page).expect("page below code limit");
            let stop = e.min(end);
            let slice = &bytes[(s - offset) as usize..(stop - offset) as usize];
            self.pages_checked += 1;
            if stop != e || !cd.page_matches(page, slice) {
                match self.invalid(Event::BadPage { page }) {
                    PageVerdict::Kill(r) => return PageVerdict::Kill(r),
                    v => verdict = v,
                }
            }
            at = e;
        }
        verdict
    }

    // ---- csops mutators (checked by the csops layer) ----

    pub(crate) fn mark_invalid(&mut self) -> Option<KillReason> {
        self.log(Event::MarkedInvalid);
        self.flags &= !CS_VALID;
        // Every signed process carries CS_KILL (Mac capture); record and warn never kill.
        if self.flags & CS_KILL != 0 && self.mode == Mode::Enforce {
            self.kill(KILL_MARKED_INVALID);
            return Some(KILL_MARKED_INVALID);
        }
        None
    }

    pub(crate) fn set_flags(&mut self, add: u32) {
        self.flags |= add;
    }

    pub(crate) fn clear_flags(&mut self, clear: u32) {
        self.flags &= !clear;
    }
}
