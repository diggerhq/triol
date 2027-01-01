//! Job control through the console: sessions, foreground groups, ^C routing, SIGTTIN,
//! SIGTTOU, orphaned groups, setsid/setpgid/tcsetpgrp errors.
mod common;
use common::Log;
use tirol_tty::consts::*;
use tirol_tty::dev::{Dev, Handle, OpenFlags, Ttys, CONSOLE, NO_PID};
use tirol_tty::errno::*;

const INIT: i32 = 1;
const SHELL: i32 = 10;
const JOB: i32 = 20; // pipeline leader, own group
const JOB2: i32 = 21; // second stage in JOB's group

/// init -> shell (session leader on the console) -> job group {20, 21}.
fn world() -> (Ttys, Handle, Log) {
    let mut t = Ttys::new();
    let mut log = Log::default();
    t.jobs.spawn(INIT, 0).unwrap();
    t.jobs.spawn(SHELL, INIT).unwrap();
    t.jobs.setsid(SHELL).unwrap();
    let h = t.open(SHELL, Dev::Console, OpenFlags::default()).unwrap();
    assert_eq!(
        t.jobs.ctty(SHELL),
        Some(CONSOLE),
        "session leader acquires the console"
    );
    t.jobs.spawn(JOB, SHELL).unwrap();
    t.jobs.setpgid(SHELL, JOB, JOB).unwrap();
    t.jobs.spawn(JOB2, SHELL).unwrap();
    t.jobs.setpgid(SHELL, JOB2, JOB).unwrap();
    log.take();
    (t, h, log)
}

fn tcsetpgrp(t: &mut Ttys, pid: i32, h: &mut Handle, pg: i32, log: &mut Log) -> Result<()> {
    let mut d = pg.to_le_bytes();
    t.ioctl(pid, h, TIOCSPGRP, &mut d, 0, log)
}
fn tcgetpgrp(t: &mut Ttys, pid: i32, h: &mut Handle, log: &mut Log) -> Result<i32> {
    let mut d = [0u8; 4];
    t.ioctl(pid, h, TIOCGPGRP, &mut d, 0, log)?;
    Ok(i32::from_le_bytes(d))
}

/// The ticket's negative control: ^C must reach the foreground job, not the shell.
#[test]
fn ctrl_c_goes_to_the_foreground_job_only() {
    let (mut t, mut h, mut log) = world();
    tcsetpgrp(&mut t, SHELL, &mut h, JOB, &mut log).unwrap();
    assert_eq!(tcgetpgrp(&mut t, JOB, &mut h, &mut log), Ok(JOB));
    t.console_input(b"\x03", 0, &mut log);
    assert_eq!(
        log.take(),
        vec![('g', JOB, SIGINT)],
        "SIGINT to the job's group, shell untouched"
    );
    t.console_input(b"\x1a", 0, &mut log);
    assert_eq!(log.take(), vec![('g', JOB, SIGTSTP)]);
    t.console_input(b"\x1c", 0, &mut log);
    assert_eq!(log.take(), vec![('g', JOB, SIGQUIT)]);
    // The shell takes the terminal back (it ignores SIGTTOU, as shells do).
    t.jobs.set_stop_sigs(SHELL, true, true);
    tcsetpgrp(&mut t, SHELL, &mut h, SHELL, &mut log).unwrap();
    t.console_input(b"\x03", 0, &mut log);
    assert_eq!(log.take(), vec![('g', SHELL, SIGINT)]);
}

#[test]
fn background_read_stops_with_sigttin() {
    let (mut t, mut h, mut log) = world();
    // Foreground: the shell. JOB's group is in the background and not orphaned (its
    // parent, the shell, is in another group of the same session).
    t.console_input(b"hi\n", 0, &mut log);
    let mut b = [0u8; 8];
    assert_eq!(t.read(JOB2, &h, &mut b, 0, &mut log), Err(Error::Restart));
    assert_eq!(
        log.take(),
        vec![('g', JOB, SIGTTIN)],
        "the whole background group stops"
    );
    // SIGTTIN ignored or blocked -> EIO, no signal.
    t.jobs.set_stop_sigs(JOB2, true, false);
    assert_eq!(
        t.read(JOB2, &h, &mut b, 0, &mut log),
        Err(Error::Errno(EIO))
    );
    assert!(log.take().is_empty());
    assert_eq!(
        t.read(SHELL, &h, &mut b, 0, &mut log),
        Ok(3),
        "foreground reads"
    );
    // A login shell's own group is orphaned (its parent is in another session), so once
    // it is in the background its reads fail EIO instead of stopping it.
    tcsetpgrp(&mut t, SHELL, &mut h, JOB, &mut log).unwrap();
    assert!(t.jobs.orphaned(SHELL));
    assert_eq!(
        t.read(SHELL, &h, &mut b, 0, &mut log),
        Err(Error::Errno(EIO))
    );
}

#[test]
fn orphaned_background_group_gets_eio() {
    let (mut t, h, mut log) = world();
    t.jobs.spawn(30, JOB).unwrap();
    t.jobs.setpgid(JOB, 30, 30).unwrap();
    assert!(
        !t.jobs.orphaned(30),
        "parent JOB is in another group of the same session"
    );
    let mut b = [0u8; 4];
    assert_eq!(t.read(30, &h, &mut b, 0, &mut log), Err(Error::Restart));
    assert_eq!(log.take(), vec![('g', 30, SIGTTIN)]);
    t.exit(JOB, &mut log);
    assert!(
        t.jobs.orphaned(30),
        "reparented to init, outside the session"
    );
    assert_eq!(t.read(30, &h, &mut b, 0, &mut log), Err(Error::Errno(EIO)));
    assert!(log.take().is_empty());
}

#[test]
fn background_write_obeys_tostop() {
    let (mut t, mut h, mut log) = world();
    // JOB stays in the background: foreground is the shell.
    assert_eq!(
        t.write(JOB, &h, b"bg\n", 0, &mut log),
        Ok(3),
        "no TOSTOP: writes go through"
    );
    let mut ta = t.termios(CONSOLE);
    ta.lflag |= TOSTOP;
    let mut d = ta.to_bytes();
    t.ioctl(SHELL, &mut h, TIOCSETA, &mut d, 0, &mut log)
        .unwrap();
    assert_eq!(t.write(JOB, &h, b"bg\n", 0, &mut log), Err(Error::Restart));
    assert_eq!(log.take(), vec![('g', JOB, SIGTTOU)]);
    assert_eq!(t.write(SHELL, &h, b"fg\n", 0, &mut log), Ok(3));
}

#[test]
fn background_tcsetattr_stops_with_sigttou() {
    let (mut t, mut h, mut log) = world();
    let mut d = t.termios(CONSOLE).to_bytes();
    assert_eq!(
        t.ioctl(JOB, &mut h, TIOCSETA, &mut d, 0, &mut log),
        Err(Error::Restart)
    );
    assert_eq!(log.take(), vec![('g', JOB, SIGTTOU)]);
    // Getting attributes from the background is fine.
    assert_eq!(t.ioctl(JOB, &mut h, TIOCGETA, &mut d, 0, &mut log), Ok(()));
}

#[test]
fn tcsetpgrp_rules() {
    let (mut t, mut h, mut log) = world();
    assert_eq!(
        tcsetpgrp(&mut t, SHELL, &mut h, 999, &mut log),
        Err(Error::Errno(EPERM)),
        "no such group"
    );
    assert_eq!(
        tcsetpgrp(&mut t, SHELL, &mut h, INIT, &mut log),
        Err(Error::Errno(EPERM)),
        "other session"
    );
    assert_eq!(
        tcsetpgrp(&mut t, SHELL, &mut h, -1, &mut log),
        Err(Error::Errno(EINVAL))
    );
    // A process in another session: the console is not its terminal.
    assert_eq!(
        tcsetpgrp(&mut t, INIT, &mut h, INIT, &mut log),
        Err(Error::Errno(ENOTTY))
    );
    assert_eq!(
        tcgetpgrp(&mut t, INIT, &mut h, &mut log),
        Err(Error::Errno(ENOTTY))
    );
    let mut d = [0u8; 4];
    t.ioctl(SHELL, &mut h, TIOCGSID, &mut d, 0, &mut log)
        .unwrap();
    assert_eq!(i32::from_le_bytes(d), SHELL);
}

#[test]
fn setsid_setpgid_rules() {
    let (mut t, _h, _log) = world();
    assert_eq!(
        t.jobs.setsid(SHELL),
        Err(Error::Errno(EPERM)),
        "group leader"
    );
    assert_eq!(t.jobs.setsid(JOB), Err(Error::Errno(EPERM)), "group leader");
    assert_eq!(t.jobs.setsid(JOB2), Ok(JOB2));
    assert_eq!(t.jobs.ctty(JOB2), None, "new session has no terminal");
    assert_eq!(
        t.jobs.setpgid(SHELL, JOB2, JOB2),
        Err(Error::Errno(EPERM)),
        "session leader"
    );
    assert_eq!(t.jobs.setpgid(SHELL, 999, 0), Err(Error::Errno(ESRCH)));
    assert_eq!(
        t.jobs.setpgid(JOB, SHELL, 0),
        Err(Error::Errno(ESRCH)),
        "not a child"
    );
    t.jobs.spawn(40, SHELL).unwrap();
    assert_eq!(
        t.jobs.setpgid(SHELL, 40, 777),
        Err(Error::Errno(EPERM)),
        "no such group"
    );
    t.jobs.mark_exec(40);
    assert_eq!(
        t.jobs.setpgid(SHELL, 40, 40),
        Err(Error::Errno(EACCES)),
        "child has exec'd"
    );
    assert_eq!(t.jobs.setpgid(SHELL, 0, -1), Err(Error::Errno(EINVAL)));
    assert_eq!(t.jobs.getpgid(JOB2), Ok(JOB2));
    assert_eq!(t.jobs.getsid(999), Err(Error::Errno(ESRCH)));
}

#[test]
fn dev_tty_and_tiocnotty() {
    let (mut t, _h, mut log) = world();
    let mut ct = t.open(JOB, Dev::Ctty, OpenFlags::default()).unwrap();
    assert_eq!(ct.tty, CONSOLE);
    assert_eq!(
        t.open(INIT, Dev::Ctty, OpenFlags::default()),
        Err(Error::Errno(ENXIO))
    );
    assert_eq!(
        t.ioctl(JOB, &mut ct, TIOCNOTTY, &mut [], 0, &mut log),
        Ok(())
    );
    assert_eq!(
        t.open(JOB, Dev::Ctty, OpenFlags::default()),
        Err(Error::Errno(ENXIO))
    );
    let mut sh = t.open(SHELL, Dev::Ctty, OpenFlags::default()).unwrap();
    assert_eq!(
        t.ioctl(SHELL, &mut sh, TIOCNOTTY, &mut [], 0, &mut log),
        Err(Error::Errno(EINVAL)),
        "leader"
    );
}

#[test]
fn session_leader_exit_hangs_up_foreground() {
    let (mut t, mut h, mut log) = world();
    tcsetpgrp(&mut t, SHELL, &mut h, JOB, &mut log).unwrap();
    t.exit(SHELL, &mut log);
    assert_eq!(log.take(), vec![('g', JOB, SIGHUP)]);
    assert_eq!(t.foreground(CONSOLE), None);
    assert_eq!(t.jobs.ctty(JOB), None);
    assert_eq!(
        tcgetpgrp(&mut t, JOB, &mut h, &mut log),
        Err(Error::Errno(ENOTTY))
    );
    let _ = NO_PID;
}

#[test]
fn tiocsctty_rules() {
    let mut t = Ttys::new();
    let mut log = Log::default();
    t.jobs.spawn(1, 0).unwrap();
    t.jobs.spawn(2, 1).unwrap();
    let mut h = t
        .open(
            1,
            Dev::Console,
            OpenFlags {
                noctty: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(t.jobs.ctty(1), None, "O_NOCTTY");
    assert_eq!(
        t.ioctl(2, &mut h, TIOCSCTTY, &mut [], 0, &mut log),
        Err(Error::Errno(EPERM)),
        "not a leader"
    );
    assert_eq!(t.ioctl(1, &mut h, TIOCSCTTY, &mut [], 0, &mut log), Ok(()));
    assert_eq!(
        t.jobs.ctty(2),
        Some(CONSOLE),
        "members share the session's terminal"
    );
    t.jobs.setsid(2).unwrap();
    assert_eq!(
        t.ioctl(2, &mut h, TIOCSCTTY, &mut [], 0, &mut log),
        Err(Error::Errno(EPERM)),
        "owned by another session"
    );
}

#[test]
fn winsize_and_sigwinch() {
    let (mut t, mut h, mut log) = world();
    let mut d = [24, 0, 80, 0, 0, 0, 0, 0];
    t.ioctl(SHELL, &mut h, TIOCSWINSZ, &mut d, 0, &mut log)
        .unwrap();
    assert_eq!(log.take(), vec![('g', SHELL, SIGWINCH)]);
    t.ioctl(SHELL, &mut h, TIOCSWINSZ, &mut d, 0, &mut log)
        .unwrap();
    assert!(log.take().is_empty(), "no signal when unchanged");
    let mut g = [0u8; 8];
    t.ioctl(JOB, &mut h, TIOCGWINSZ, &mut g, 0, &mut log)
        .unwrap();
    assert_eq!(g, d);
}

#[test]
fn unknown_ioctl_is_unsupported_not_silent() {
    let (mut t, mut h, mut log) = world();
    let cmd = ioc(IOC_VOID, b't', 123, 0); // TIOCSBRK
    let r = t.ioctl(SHELL, &mut h, cmd, &mut [], 0, &mut log);
    let Err(Error::Unsupported(u)) = r else {
        panic!("{r:?}")
    };
    let mut name = [0u8; 32];
    let n = u.name(&mut name);
    assert_eq!(&name[..n], b"tty_ioctl_2000747b");
    let mut d = 2i32.to_le_bytes();
    assert!(matches!(
        t.ioctl(SHELL, &mut h, TIOCSETD, &mut d, 0, &mut log),
        Err(Error::Unsupported(_))
    ));
}
