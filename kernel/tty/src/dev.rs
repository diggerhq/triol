//! Terminal devices: the console (`/dev/console`, serial and boot screen), the controlling
//! terminal alias (`/dev/tty`) and pseudo-terminals (`/dev/ptmx`, `/dev/ttysNNN`), with the
//! job-control rules applied to read, write and ioctl.
//!
//! The VFS (F01) has no character devices yet; it will route `open` of these paths and the
//! descriptor calls on the returned [`Handle`] here (README, Stubs).

use crate::consts::*;
use crate::errno::*;
use crate::jobs::{Jobs, Pid, Signals, TtyId};
use crate::ldisc::{Ldisc, Read};
use crate::termios::{Termios, Winsize};

/// Number of pseudo-terminal pairs (`/dev/ttys000` .. `/dev/ttys015`).
pub const NPTY: usize = 16;
/// The console's terminal id.
pub const CONSOLE: TtyId = 0;
/// `TIOCGPGRP` result when the terminal has no foreground group (XNU `NO_PID`).
pub const NO_PID: i32 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dev {
    Console,
    /// `/dev/tty`: the caller's controlling terminal.
    Ctty,
    /// `/dev/ptmx`: allocates a new pair, returns its master.
    Ptmx,
    /// `/dev/ttysNNN`.
    PtySlave(u8),
}

impl Dev {
    /// Maps a device path to a device, or None for paths this layer does not own.
    pub fn lookup(path: &[u8]) -> Option<Dev> {
        match path {
            b"/dev/console" => Some(Dev::Console),
            b"/dev/tty" => Some(Dev::Ctty),
            b"/dev/ptmx" => Some(Dev::Ptmx),
            _ => {
                let rest = path.strip_prefix(b"/dev/ttys")?;
                if rest.len() != 3 || !rest.iter().all(u8::is_ascii_digit) {
                    return None;
                }
                let n = rest
                    .iter()
                    .fold(0usize, |a, d| a * 10 + (d - b'0') as usize);
                (n < NPTY).then_some(Dev::PtySlave(n as u8))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The terminal side (console or pty slave): goes through the line discipline.
    Tty,
    /// The pty master: writes are terminal input, reads are terminal output.
    Master,
}

/// One open of a terminal device (an open file description, held by the VFS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    pub tty: TtyId,
    pub side: Side,
    /// Opened through `/dev/tty`.
    pub via_ctty: bool,
    pub nonblock: bool,
}

/// Open flags the terminal layer looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenFlags {
    pub nonblock: bool,
    pub noctty: bool,
}

impl OpenFlags {
    /// The bits of an `open(2)` flags word (F01's `tirol_vfs::consts`) a terminal uses.
    pub fn from_open(flags: u32) -> OpenFlags {
        OpenFlags {
            nonblock: flags & tirol_vfs::consts::O_NONBLOCK != 0,
            noctty: flags & tirol_vfs::consts::O_NOCTTY != 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Tty {
    ld: Ldisc,
    ws: Winsize,
    /// Session this is the controlling terminal of.
    session: Option<Pid>,
    /// Foreground process group.
    pgrp: Option<Pid>,
    opens: u32,
    excl: bool,
    /// Carrier lost (pty master closed): reads return 0, writes fail EIO.
    hungup: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Pty {
    used: bool,
    unlocked: bool,
    master_open: bool,
    slave_ever_opened: bool,
}

/// All terminals and the job-control table.
pub struct Ttys {
    ttys: [Tty; NPTY + 1],
    ptys: [Pty; NPTY],
    pub jobs: Jobs,
}

impl Default for Ttys {
    fn default() -> Self {
        Self::new()
    }
}

fn pty_of(id: TtyId) -> Option<usize> {
    (id >= 1 && (id as usize) <= NPTY).then(|| id as usize - 1)
}

fn put_int(data: &mut [u8], v: i32) -> Result<()> {
    data.get_mut(..4)
        .ok_or(Error::Errno(EFAULT))?
        .copy_from_slice(&v.to_le_bytes());
    Ok(())
}
fn get_int(data: &[u8]) -> Result<i32> {
    let b = data.get(..4).ok_or(Error::Errno(EFAULT))?;
    Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Ttys {
    pub fn new() -> Self {
        Ttys {
            ttys: core::array::from_fn(|_| Tty::default()),
            ptys: [Pty::default(); NPTY],
            jobs: Jobs::new(),
        }
    }

    /// Current attributes of terminal `id` (for tests and the console driver).
    pub fn termios(&self, id: TtyId) -> Termios {
        self.ttys[id as usize].ld.t
    }
    pub fn foreground(&self, id: TtyId) -> Option<Pid> {
        self.ttys[id as usize].pgrp
    }
    /// The name of pty slave `n`: `/dev/ttysNNN`.
    pub fn pty_name(n: usize, out: &mut [u8; PTYNAME_SIZE]) -> usize {
        let s = b"/dev/ttys";
        out[..s.len()].copy_from_slice(s);
        out[9] = b'0' + (n / 100 % 10) as u8;
        out[10] = b'0' + (n / 10 % 10) as u8;
        out[11] = b'0' + (n % 10) as u8;
        out[12] = 0;
        12
    }

    // ------------------------------------------------------------- devices

    /// Feeds bytes received on the console (UART or boot-screen keyboard) at time `now`.
    pub fn console_input(&mut self, bytes: &[u8], now: u64, sig: &mut dyn Signals) {
        for &b in bytes {
            self.input(CONSOLE, b, now, sig);
        }
    }
    /// Takes console output for the serial port and the boot-screen console (V01), which
    /// both show the same bytes.
    pub fn console_output(&mut self, out: &mut [u8]) -> usize {
        self.ttys[CONSOLE as usize].ld.take_output(out)
    }

    fn input(&mut self, id: TtyId, b: u8, now: u64, sig: &mut dyn Signals) {
        let t = &mut self.ttys[id as usize];
        if let Some(s) = t.ld.input(b, now) {
            if let Some(pg) = t.pgrp {
                sig.signal_pgrp(pg, s);
            }
        }
    }

    // ------------------------------------------------------------- open / close

    /// The console handle behind a process's standard streams. F01 gives a new process
    /// descriptors 0-2 as `tirol_vfs::Slot::Console(n)` and answers `Error::Console(n)` for
    /// them; the BSD layer serves those through this handle. It opens `/dev/console` like
    /// init does, so a session leader without a terminal acquires the console.
    pub fn stdio(&mut self, pid: Pid) -> Result<Handle> {
        self.open(pid, Dev::Console, OpenFlags::default())
    }

    pub fn open(&mut self, pid: Pid, dev: Dev, fl: OpenFlags) -> Result<Handle> {
        let p = *self.jobs.get(pid).ok_or(Error::Errno(ESRCH))?;
        let (id, side, via_ctty) = match dev {
            Dev::Console => (CONSOLE, Side::Tty, false),
            Dev::Ctty => (
                self.jobs.ctty(pid).ok_or(Error::Errno(ENXIO))?,
                Side::Tty,
                true,
            ),
            Dev::Ptmx => {
                let n = self
                    .ptys
                    .iter()
                    .position(|x| !x.used)
                    .ok_or(Error::Errno(EAGAIN))?;
                self.ptys[n] = Pty {
                    used: true,
                    unlocked: false,
                    master_open: true,
                    slave_ever_opened: false,
                };
                let t = &mut self.ttys[n + 1];
                *t = Tty::default();
                return Ok(Handle {
                    tty: n as TtyId + 1,
                    side: Side::Master,
                    via_ctty: false,
                    nonblock: fl.nonblock,
                });
            }
            Dev::PtySlave(n) => {
                let pt = self.ptys.get(n as usize).ok_or(Error::Errno(ENXIO))?;
                if !pt.used || !pt.master_open {
                    return Err(Error::Errno(ENXIO));
                }
                if !pt.unlocked {
                    return Err(Error::Errno(EAGAIN));
                }
                (n as TtyId + 1, Side::Tty, false)
            }
        };
        let t = &mut self.ttys[id as usize];
        if t.excl && !via_ctty {
            return Err(Error::Errno(EBUSY));
        }
        if let Some(n) = pty_of(id) {
            if t.opens == 0 {
                // A fresh slave open starts from the default attributes.
                t.ld = Ldisc::new();
                t.hungup = false;
            }
            self.ptys[n].slave_ever_opened = true;
        }
        let t = &mut self.ttys[id as usize];
        t.opens += 1;
        // A session leader without a terminal acquires the first one it opens.
        if !fl.noctty
            && p.sid == pid
            && self.jobs.session_ctty(p.sid).is_none()
            && t.session.is_none()
        {
            t.session = Some(p.sid);
            t.pgrp = Some(p.pgid);
            self.jobs.attach(pid, id);
        }
        Ok(Handle {
            tty: id,
            side,
            via_ctty,
            nonblock: fl.nonblock,
        })
    }

    pub fn close(&mut self, h: &Handle, sig: &mut dyn Signals) {
        match h.side {
            Side::Master => {
                if let Some(n) = pty_of(h.tty) {
                    self.ptys[n].master_open = false;
                    self.hangup(h.tty, sig);
                    if self.ttys[h.tty as usize].opens == 0 {
                        self.ptys[n].used = false;
                    }
                }
            }
            Side::Tty => {
                let t = &mut self.ttys[h.tty as usize];
                t.opens = t.opens.saturating_sub(1);
                if t.opens == 0 {
                    t.excl = false;
                    if let Some(n) = pty_of(h.tty) {
                        if !self.ptys[n].master_open {
                            self.ptys[n].used = false;
                        }
                    }
                }
            }
        }
    }

    /// Carrier loss: SIGHUP to the session leader unless CLOCAL, then the terminal reads
    /// end of file and refuses writes.
    fn hangup(&mut self, id: TtyId, sig: &mut dyn Signals) {
        let t = &mut self.ttys[id as usize];
        t.hungup = true;
        t.ld.flush(FREAD | FWRITE);
        if t.ld.t.cflag & CLOCAL == 0 {
            if let Some(sid) = t.session {
                sig.signal_pid(sid, SIGHUP);
            }
        }
    }

    /// Process exit (stub hook for F06). A session leader's exit revokes its controlling
    /// terminal and sends SIGHUP to that terminal's foreground group.
    pub fn exit(&mut self, pid: Pid, sig: &mut dyn Signals) {
        if let Some((_sid, id)) = self.jobs.exit(pid) {
            let t = &mut self.ttys[id as usize];
            if let Some(pg) = t.pgrp {
                sig.signal_pgrp(pg, SIGHUP);
            }
            t.session = None;
            t.pgrp = None;
        }
    }

    // ------------------------------------------------------------- job control

    fn is_ctty(&self, pid: Pid, id: TtyId) -> bool {
        let Some(p) = self.jobs.get(pid) else {
            return false;
        };
        self.jobs.ctty(pid) == Some(id) && self.ttys[id as usize].session == Some(p.sid)
    }
    fn is_background(&self, pid: Pid, id: TtyId) -> bool {
        let Some(p) = self.jobs.get(pid) else {
            return false;
        };
        self.is_ctty(pid, id) && self.ttys[id as usize].pgrp != Some(p.pgid)
    }
    /// SIGTTOU rule for writes with TOSTOP and for attribute-changing ioctls.
    fn check_ttou(&self, pid: Pid, id: TtyId, sig: &mut dyn Signals) -> Result<()> {
        if !self.is_background(pid, id) {
            return Ok(());
        }
        let p = *self.jobs.get(pid).ok_or(Error::Errno(ESRCH))?;
        if p.ttou_masked {
            return Ok(());
        }
        if self.jobs.orphaned(p.pgid) {
            return Err(Error::Errno(EIO));
        }
        sig.signal_pgrp(p.pgid, SIGTTOU);
        Err(Error::Restart)
    }

    // ------------------------------------------------------------- read / write

    pub fn read(
        &mut self,
        pid: Pid,
        h: &Handle,
        buf: &mut [u8],
        now: u64,
        sig: &mut dyn Signals,
    ) -> Result<usize> {
        let id = h.tty;
        let block = |until| {
            if h.nonblock {
                Error::Errno(EAGAIN)
            } else {
                Error::Block { until }
            }
        };
        if h.side == Side::Master {
            let n = self.ttys[id as usize].ld.take_output(buf);
            if n > 0 || buf.is_empty() {
                return Ok(n);
            }
            let n = pty_of(id).ok_or(Error::Errno(ENXIO))?;
            if self.ptys[n].slave_ever_opened && self.ttys[id as usize].opens == 0 {
                return Ok(0);
            }
            return Err(block(None));
        }
        if self.is_background(pid, id) {
            let p = *self.jobs.get(pid).ok_or(Error::Errno(ESRCH))?;
            if p.ttin_masked || self.jobs.orphaned(p.pgid) {
                return Err(Error::Errno(EIO));
            }
            sig.signal_pgrp(p.pgid, SIGTTIN);
            return Err(Error::Restart);
        }
        let t = &mut self.ttys[id as usize];
        if t.hungup {
            return Ok(0);
        }
        match t.ld.read(buf, now) {
            Read::Done(n) => Ok(n),
            Read::Block { until } => Err(block(until)),
        }
    }

    pub fn write(
        &mut self,
        pid: Pid,
        h: &Handle,
        src: &[u8],
        now: u64,
        sig: &mut dyn Signals,
    ) -> Result<usize> {
        let id = h.tty;
        if h.side == Side::Master {
            if self.ttys[id as usize].hungup {
                return Err(Error::Errno(EIO));
            }
            for &b in src {
                self.input(id, b, now, sig);
            }
            return Ok(src.len());
        }
        if self.ttys[id as usize].hungup {
            return Err(Error::Errno(EIO));
        }
        if self.ttys[id as usize].ld.t.lflag & TOSTOP != 0 {
            self.check_ttou(pid, id, sig)?;
        }
        if src.is_empty() {
            return Ok(0);
        }
        match self.ttys[id as usize].ld.write(src) {
            0 if h.nonblock => Err(Error::Errno(EAGAIN)),
            0 => Err(Error::Block { until: None }),
            n => Ok(n),
        }
    }

    // ------------------------------------------------------------- ioctl

    /// ioctl(2) on a terminal handle. `data` is the argument buffer of `ioc_len(cmd)` bytes
    /// the generic layer copied in (IOC_IN) and will copy out (IOC_OUT).
    pub fn ioctl(
        &mut self,
        pid: Pid,
        h: &mut Handle,
        cmd: u32,
        data: &mut [u8],
        now: u64,
        sig: &mut dyn Signals,
    ) -> Result<()> {
        let id = h.tty;
        let master = h.side == Side::Master;
        // Calls that change the terminal stop a background job first (SIGTTOU).
        if !master
            && matches!(
                cmd,
                TIOCSETA
                    | TIOCSETAW
                    | TIOCSETAF
                    | TIOCSETD
                    | TIOCFLUSH
                    | TIOCSPGRP
                    | TIOCSTI
                    | TIOCSWINSZ
                    | TIOCSTART
                    | TIOCSTOP
                    | TIOCDRAIN
            )
        {
            self.check_ttou(pid, id, sig)?;
        }
        match cmd {
            FIONBIO => {
                h.nonblock = get_int(data)? != 0;
                Ok(())
            }
            FIONREAD => {
                let t = &self.ttys[id as usize];
                let n = if master {
                    t.ld.outq_len()
                } else {
                    t.ld.readable()
                };
                put_int(data, n as i32)
            }
            TIOCPTYGRANT | TIOCPTYUNLK | TIOCPTYGNAME if !master => Err(Error::Errno(ENOTTY)),
            TIOCPTYGRANT => Ok(()),
            TIOCPTYUNLK => {
                let n = pty_of(id).ok_or(Error::Errno(ENOTTY))?;
                self.ptys[n].unlocked = true;
                Ok(())
            }
            TIOCPTYGNAME => {
                let n = pty_of(id).ok_or(Error::Errno(ENOTTY))?;
                let mut name = [0u8; PTYNAME_SIZE];
                Self::pty_name(n, &mut name);
                data.get_mut(..PTYNAME_SIZE)
                    .ok_or(Error::Errno(EFAULT))?
                    .copy_from_slice(&name);
                Ok(())
            }
            TIOCGETA => {
                let b = self.ttys[id as usize].ld.t.to_bytes();
                data.get_mut(..TERMIOS_SIZE)
                    .ok_or(Error::Errno(EFAULT))?
                    .copy_from_slice(&b);
                Ok(())
            }
            TIOCSETA | TIOCSETAW | TIOCSETAF => {
                let mut b = [0u8; TERMIOS_SIZE];
                b.copy_from_slice(data.get(..TERMIOS_SIZE).ok_or(Error::Errno(EFAULT))?);
                let new = Termios::from_bytes(&b);
                let soft = new.cflag & CIGNORE != 0;
                // Output drains synchronously to the console and pty master here, so
                // TIOCSETAW/TIOCSETAF need no wait.
                self.ttys[id as usize]
                    .ld
                    .set_attr(&new, cmd == TIOCSETAF, soft);
                Ok(())
            }
            TIOCGWINSZ => {
                let b = self.ttys[id as usize].ws.to_bytes();
                data.get_mut(..WINSIZE_SIZE)
                    .ok_or(Error::Errno(EFAULT))?
                    .copy_from_slice(&b);
                Ok(())
            }
            TIOCSWINSZ => {
                let mut b = [0u8; WINSIZE_SIZE];
                b.copy_from_slice(data.get(..WINSIZE_SIZE).ok_or(Error::Errno(EFAULT))?);
                let ws = Winsize::from_bytes(&b);
                let t = &mut self.ttys[id as usize];
                if t.ws != ws {
                    t.ws = ws;
                    if let Some(pg) = t.pgrp {
                        sig.signal_pgrp(pg, SIGWINCH);
                    }
                }
                Ok(())
            }
            TIOCGETD => put_int(data, TTYDISC),
            TIOCSETD => match get_int(data)? {
                TTYDISC => Ok(()),
                d => Err(Error::Unsupported(Unsupported::Ldisc(d))),
            },
            TIOCOUTQ => put_int(data, self.ttys[id as usize].ld.outq_len() as i32),
            TIOCFLUSH => {
                let mut which = get_int(data)? & (FREAD | FWRITE);
                if which == 0 {
                    which = FREAD | FWRITE;
                }
                self.ttys[id as usize].ld.flush(which);
                Ok(())
            }
            TIOCSTOP => {
                self.ttys[id as usize].ld.stopped = true;
                Ok(())
            }
            TIOCSTART => {
                self.ttys[id as usize].ld.stopped = false;
                Ok(())
            }
            TIOCDRAIN => Ok(()),
            TIOCEXCL => {
                self.ttys[id as usize].excl = true;
                Ok(())
            }
            TIOCNXCL => {
                self.ttys[id as usize].excl = false;
                Ok(())
            }
            TIOCSTI => {
                let c = *data.first().ok_or(Error::Errno(EFAULT))?;
                if !master && !self.is_ctty(pid, id) {
                    return Err(Error::Errno(EACCES));
                }
                self.input(id, c, now, sig);
                Ok(())
            }
            TIOCGPGRP => {
                if master {
                    return put_int(data, self.ttys[id as usize].pgrp.unwrap_or(NO_PID));
                }
                if !self.is_ctty(pid, id) {
                    return Err(Error::Errno(ENOTTY));
                }
                put_int(data, self.ttys[id as usize].pgrp.unwrap_or(NO_PID))
            }
            TIOCSPGRP => {
                if master || !self.is_ctty(pid, id) {
                    return Err(Error::Errno(ENOTTY));
                }
                let pgid = get_int(data)?;
                if pgid < 0 {
                    return Err(Error::Errno(EINVAL));
                }
                let sid = self.jobs.getsid(pid)?;
                if !self.jobs.pgrp_exists_in(pgid, sid) {
                    return Err(Error::Errno(EPERM));
                }
                self.ttys[id as usize].pgrp = Some(pgid);
                Ok(())
            }
            TIOCGSID => {
                if master || !self.is_ctty(pid, id) {
                    return Err(Error::Errno(ENOTTY));
                }
                put_int(data, self.ttys[id as usize].session.unwrap_or(NO_PID))
            }
            TIOCSCTTY => {
                if master {
                    return Err(Error::Errno(ENOTTY));
                }
                let p = *self.jobs.get(pid).ok_or(Error::Errno(ESRCH))?;
                let t = &self.ttys[id as usize];
                let mine = t.session == Some(p.sid);
                if p.sid != pid
                    || ((self.jobs.session_ctty(p.sid).is_some() || t.session.is_some()) && !mine)
                {
                    return Err(Error::Errno(EPERM));
                }
                let t = &mut self.ttys[id as usize];
                t.session = Some(p.sid);
                t.pgrp = Some(p.pgid);
                self.jobs.attach(pid, id);
                Ok(())
            }
            TIOCNOTTY => {
                if !h.via_ctty {
                    return Err(Error::Errno(ENOTTY));
                }
                let p = *self.jobs.get(pid).ok_or(Error::Errno(ESRCH))?;
                if p.sid == pid {
                    return Err(Error::Errno(EINVAL));
                }
                self.jobs.drop_controlt(pid);
                Ok(())
            }
            _ => Err(Error::Unsupported(Unsupported::Ioctl(cmd))),
        }
    }
}
