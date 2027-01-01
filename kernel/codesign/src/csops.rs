//! `csops` and `csops_audittoken` (BSD syscalls 169 and 170) over a process table.

use crate::blob::CSMAGIC_EMBEDDED_SIGNATURE;
use crate::flags::*;
use crate::process::{CsProcess, KillReason};

pub const EPERM: i32 = 1;
pub const ESRCH: i32 = 3;
pub const EINVAL: i32 = 22;
pub const ERANGE: i32 = 34;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CsopsError {
    Errno(i32),
    /// Known op that Tirol does not implement: the syscall layer reports T0 UNSUPPORTED.
    Unsupported(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CsopsOk {
    /// Bytes written to the caller's buffer.
    pub written: usize,
    /// The target (the caller itself, for mark ops) must now die.
    pub kill: Option<KillReason>,
}

/// An audit token as the eight 32-bit words user space passes; pid is word 5 and the pid
/// version word 7.
pub type AuditToken = [u32; 8];

fn ok(written: usize) -> Result<CsopsOk, CsopsError> {
    Ok(CsopsOk {
        written,
        kill: None,
    })
}

fn err(e: i32) -> Result<CsopsOk, CsopsError> {
    Err(CsopsError::Errno(e))
}

/// Copies a blob out. Short buffers get the 8-byte header with the real length (magic 0)
/// and `ERANGE`, so callers can size a second call.
fn copy_blob(blob: &[u8], buf: &mut [u8]) -> Result<CsopsOk, CsopsError> {
    if buf.len() < 8 {
        return err(ERANGE);
    }
    if buf.len() < blob.len() {
        buf[..4].copy_from_slice(&0u32.to_be_bytes());
        buf[4..8].copy_from_slice(&(blob.len() as u32).to_be_bytes());
        return err(ERANGE);
    }
    buf[..blob.len()].copy_from_slice(blob);
    ok(blob.len())
}

/// Wraps a NUL-terminated string in a blob header the way identity/team-id ops return it.
fn copy_string(s: &[u8], buf: &mut [u8]) -> Result<CsopsOk, CsopsError> {
    let len = 8 + s.len() + 1;
    if buf.len() < 8 {
        return err(ERANGE);
    }
    buf[..4].copy_from_slice(&0u32.to_be_bytes());
    buf[4..8].copy_from_slice(&(len as u32).to_be_bytes());
    if buf.len() < len {
        return err(ERANGE);
    }
    buf[8..8 + s.len()].copy_from_slice(s);
    buf[8 + s.len()] = 0;
    ok(len)
}

/// `csops(pid, ops, buf, size)`. `caller` is the calling process's pid; `pid == 0` means
/// the caller.
pub fn csops(
    procs: &mut [CsProcess],
    caller: i32,
    pid: i32,
    op: u32,
    buf: &mut [u8],
) -> Result<CsopsOk, CsopsError> {
    csops_internal(procs, caller, pid, op, buf, None)
}

/// `csops_audittoken(pid, ops, buf, size, token)`: as `csops`, but the target must also
/// match the token's pid and pid version.
pub fn csops_audittoken(
    procs: &mut [CsProcess],
    caller: i32,
    pid: i32,
    op: u32,
    buf: &mut [u8],
    token: Option<&AuditToken>,
) -> Result<CsopsOk, CsopsError> {
    let Some(t) = token else { return err(EINVAL) };
    csops_internal(procs, caller, pid, op, buf, Some(t))
}

fn csops_internal(
    procs: &mut [CsProcess],
    caller: i32,
    pid: i32,
    op: u32,
    buf: &mut [u8],
    token: Option<&AuditToken>,
) -> Result<CsopsOk, CsopsError> {
    match op {
        CS_OPS_PIDPATH
        | CS_OPS_PIDOFFSET
        | CS_OPS_CLEARINSTALLER
        | CS_OPS_CLEARPLATFORM
        | CS_OPS_VALIDATION_CATEGORY => return Err(CsopsError::Unsupported(op)),
        CS_OPS_STATUS..=CS_OPS_DER_ENTITLEMENTS_BLOB => {}
        _ => return err(EINVAL),
    }
    let target = if pid == 0 { caller } else { pid };
    let Some(p) = procs.iter_mut().find(|p| p.pid == target) else {
        return err(ESRCH);
    };
    if let Some(t) = token {
        if t[5] as i32 != p.pid || t[7] as i32 != p.pidversion {
            return err(ESRCH);
        }
    }
    let is_self = p.pid == caller;
    let flags = p.flags();
    match op {
        CS_OPS_STATUS => {
            if buf.len() < 4 {
                return err(EINVAL);
            }
            buf[..4].copy_from_slice(&flags.to_ne_bytes());
            ok(4)
        }
        CS_OPS_CDHASH => {
            let Some(h) = p.cdhash() else {
                return err(EINVAL);
            };
            // Short buffer: EINVAL, not ERANGE (macOS 27.2.1 capture, 19-byte buffer).
            if buf.len() < h.len() {
                return err(EINVAL);
            }
            buf[..20].copy_from_slice(&h);
            ok(20)
        }
        CS_OPS_ENTITLEMENTS_BLOB
        | CS_OPS_DER_ENTITLEMENTS_BLOB
        | CS_OPS_BLOB
        | CS_OPS_IDENTITY
        | CS_OPS_TEAMID => {
            if flags & (CS_VALID | CS_DEBUGGED) == 0 {
                return err(EINVAL);
            }
            let Some(sig) = p.signature() else {
                return err(EINVAL);
            };
            match op {
                CS_OPS_ENTITLEMENTS_BLOB => match sig.entitlements {
                    Some(b) => copy_blob(b.bytes, buf),
                    None => ok(0),
                },
                CS_OPS_DER_ENTITLEMENTS_BLOB => match sig.der_entitlements {
                    Some(b) => copy_blob(b.bytes, buf),
                    None => ok(0),
                },
                CS_OPS_BLOB => {
                    debug_assert_eq!(
                        crate::blob::be32(sig.bytes, 0),
                        Some(CSMAGIC_EMBEDDED_SIGNATURE)
                    );
                    copy_blob(sig.bytes, buf)
                }
                CS_OPS_IDENTITY => copy_string(sig.cd.ident, buf),
                _ => match sig.cd.team_id {
                    Some(t) => copy_string(t, buf),
                    None => err(ENOENT_TEAMID),
                },
            }
        }
        // Mutators: only on the caller itself.
        _ if !is_self => err(EPERM),
        CS_OPS_MARKINVALID => Ok(CsopsOk {
            written: 0,
            kill: p.mark_invalid(),
        }),
        CS_OPS_MARKHARD => {
            p.set_flags(CS_HARD);
            if flags & CS_VALID == 0 {
                return err(EINVAL);
            }
            ok(0)
        }
        CS_OPS_MARKKILL => {
            p.set_flags(CS_KILL);
            if flags & CS_VALID == 0 {
                let r = p.mark_invalid();
                return Ok(CsopsOk {
                    written: 0,
                    kill: r,
                });
            }
            ok(0)
        }
        CS_OPS_MARKRESTRICT => {
            p.set_flags(CS_RESTRICT);
            ok(0)
        }
        CS_OPS_SET_STATUS => {
            if buf.len() < 4 {
                return err(EINVAL);
            }
            let want = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]);
            if want & !CS_SET_STATUS_ALLOWED != 0 {
                return err(EINVAL);
            }
            p.set_flags(want);
            ok(0)
        }
        CS_OPS_CLEAR_LV => {
            p.clear_flags(CS_REQUIRE_LV | CS_FORCED_LV);
            ok(0)
        }
        _ => err(EINVAL),
    }
}

/// Team-id request on a signature without one.
pub const ENOENT_TEAMID: i32 = 2;
