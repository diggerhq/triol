//! Pseudo-terminals: posix_openpt / grantpt / unlockpt / ptsname, then a session on the
//! slave driven through the master, then hangup.
mod common;
use common::Log;
use tirol_tty::consts::*;
use tirol_tty::dev::{Dev, OpenFlags, Ttys};
use tirol_tty::errno::*;

#[test]
fn openpt_session_and_hangup() {
    let mut t = Ttys::new();
    let mut log = Log::default();
    t.jobs.spawn(1, 0).unwrap();
    t.jobs.spawn(5, 1).unwrap(); // terminal emulator
    t.jobs.spawn(6, 5).unwrap(); // its child shell
    let mut m = t
        .open(
            5,
            Dev::Ptmx,
            OpenFlags {
                noctty: true,
                ..Default::default()
            },
        )
        .unwrap();
    let mut name = [0u8; PTYNAME_SIZE];
    t.ioctl(5, &mut m, TIOCPTYGRANT, &mut [], 0, &mut log)
        .unwrap();
    t.ioctl(5, &mut m, TIOCPTYGNAME, &mut name, 0, &mut log)
        .unwrap();
    assert_eq!(&name[..13], b"/dev/ttys000\0");
    let dev = Dev::lookup(&name[..12]).unwrap();
    assert_eq!(
        t.open(6, dev, OpenFlags::default()),
        Err(Error::Errno(EAGAIN)),
        "still locked"
    );
    t.ioctl(5, &mut m, TIOCPTYUNLK, &mut [], 0, &mut log)
        .unwrap();

    t.jobs.setsid(6).unwrap();
    let mut s = t.open(6, dev, OpenFlags::default()).unwrap();
    assert_eq!(
        t.jobs.ctty(6),
        Some(s.tty),
        "the child's session acquires the slave"
    );
    let mut ws = [40, 0, 120, 0, 0, 0, 0, 0];
    t.ioctl(5, &mut m, TIOCSWINSZ, &mut ws, 0, &mut log)
        .unwrap();
    assert_eq!(
        log.take(),
        vec![('g', 6, SIGWINCH)],
        "resize from the master signals the slave's foreground"
    );

    // Typing on the master: echo comes back on the master, the line reaches the slave.
    assert_eq!(t.write(5, &m, b"echo hi\r", 0, &mut log), Ok(8));
    let mut b = [0u8; 64];
    let n = t.read(5, &m, &mut b, 0, &mut log).unwrap();
    assert_eq!(&b[..n], b"echo hi\r\n");
    let n = t.read(6, &s, &mut b, 0, &mut log).unwrap();
    assert_eq!(&b[..n], b"echo hi\n");
    t.write(6, &s, b"hi\n", 0, &mut log).unwrap();
    let n = t.read(5, &m, &mut b, 0, &mut log).unwrap();
    assert_eq!(&b[..n], b"hi\r\n");
    m.nonblock = true;
    assert_eq!(
        t.read(5, &m, &mut b, 0, &mut log),
        Err(Error::Errno(EAGAIN))
    );
    t.write(5, &m, b"\x03", 0, &mut log).unwrap();
    assert_eq!(log.take(), vec![('g', 6, SIGINT)]);
    // Master ioctls that only slaves take.
    assert_eq!(
        t.ioctl(6, &mut s, TIOCPTYUNLK, &mut [], 0, &mut log),
        Err(Error::Errno(ENOTTY))
    );

    // Second pair gets the next name.
    let mut m2 = t.open(5, Dev::Ptmx, OpenFlags::default()).unwrap();
    t.ioctl(5, &mut m2, TIOCPTYGNAME, &mut name, 0, &mut log)
        .unwrap();
    assert_eq!(&name[..13], b"/dev/ttys001\0");

    // Master closes: SIGHUP to the session leader, slave reads EOF, writes fail.
    t.close(&m, &mut log);
    assert_eq!(log.take(), vec![('p', 6, SIGHUP)]);
    assert_eq!(t.read(6, &s, &mut b, 0, &mut log), Ok(0));
    assert_eq!(t.write(6, &s, b"x", 0, &mut log), Err(Error::Errno(EIO)));
    assert_eq!(
        t.open(6, dev, OpenFlags::default()),
        Err(Error::Errno(ENXIO))
    );
}

#[test]
fn slave_close_gives_master_eof() {
    let mut t = Ttys::new();
    let mut log = Log::default();
    t.jobs.spawn(1, 0).unwrap();
    let mut m = t.open(1, Dev::Ptmx, OpenFlags::default()).unwrap();
    t.ioctl(1, &mut m, TIOCPTYUNLK, &mut [], 0, &mut log)
        .unwrap();
    let mut b = [0u8; 8];
    assert_eq!(
        t.read(1, &m, &mut b, 0, &mut log),
        Err(Error::Block { until: None }),
        "slave never opened"
    );
    let s = t
        .open(
            1,
            Dev::PtySlave(0),
            OpenFlags {
                noctty: true,
                ..Default::default()
            },
        )
        .unwrap();
    t.close(&s, &mut log);
    assert_eq!(t.read(1, &m, &mut b, 0, &mut log), Ok(0));
}

#[test]
fn lookup_paths() {
    assert_eq!(Dev::lookup(b"/dev/tty"), Some(Dev::Ctty));
    assert_eq!(Dev::lookup(b"/dev/console"), Some(Dev::Console));
    assert_eq!(Dev::lookup(b"/dev/ptmx"), Some(Dev::Ptmx));
    assert_eq!(Dev::lookup(b"/dev/ttys015"), Some(Dev::PtySlave(15)));
    assert_eq!(Dev::lookup(b"/dev/ttys016"), None);
    assert_eq!(Dev::lookup(b"/dev/ttys1"), None);
    assert_eq!(Dev::lookup(b"/dev/null"), None);
}

#[test]
fn tcsaflush_through_the_ioctl_discards_typeahead_but_tcsanow_keeps_it() {
    for (cmd, expect) in [(TIOCSETA, &b"abc\n"[..]), (TIOCSETAF, &b"xy\n"[..])] {
        let mut t = Ttys::new();
        let mut log = Log::default();
        t.jobs.spawn(1, 0).unwrap();
        t.jobs.spawn(5, 1).unwrap();
        t.jobs.spawn(6, 5).unwrap();
        let noctty = OpenFlags {
            noctty: true,
            ..Default::default()
        };
        let mut m = t.open(5, Dev::Ptmx, noctty).unwrap();
        t.ioctl(5, &mut m, TIOCPTYGRANT, &mut [], 0, &mut log)
            .unwrap();
        t.ioctl(5, &mut m, TIOCPTYUNLK, &mut [], 0, &mut log)
            .unwrap();
        t.jobs.setsid(6).unwrap();
        let mut s = t.open(6, Dev::PtySlave(0), OpenFlags::default()).unwrap();
        t.write(5, &m, b"abc\r", 0, &mut log).unwrap();
        let mut d = [0u8; TERMIOS_SIZE];
        t.ioctl(6, &mut s, TIOCGETA, &mut d, 0, &mut log).unwrap();
        t.ioctl(6, &mut s, cmd, &mut d, 0, &mut log).unwrap();
        t.write(5, &m, b"xy\r", 0, &mut log).unwrap();
        let mut b = [0u8; 64];
        let n = t.read(6, &s, &mut b, 0, &mut log).unwrap();
        assert_eq!(&b[..n], expect, "ioctl {cmd:#x}");
    }
}
