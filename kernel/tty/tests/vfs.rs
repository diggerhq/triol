//! Integration with F01 (`tirol-vfs`, merged in 4d760e4): a new process's descriptors 0-2
//! are F01 console slots; the BSD layer serves them through the console terminal, and
//! `open(2)` flag words reach the terminal through `OpenFlags::from_open`.
mod common;
use common::Log;
use tirol_tty::dev::{Dev, OpenFlags, Ttys};
use tirol_tty::errno::*;
use tirol_vfs::consts::{O_NOCTTY, O_NONBLOCK, O_RDWR};
use tirol_vfs::{Error as VfsError, Slot, Vfs};

#[test]
fn console_slots_read_and_write_the_console_tty() {
    let mut v = Box::new(Vfs::new());
    let mut files = v.new_proc();
    let mut t = Ttys::new();
    let mut log = Log::default();
    t.jobs.spawn(1, 0).unwrap();
    let h = t.stdio(1).unwrap();
    assert_eq!(t.jobs.ctty(1), Some(h.tty), "init acquires the console");

    // F01 hands fd 0 and fd 1 to the BSD layer as console streams.
    let mut b = [0u8; 16];
    assert_eq!(files.slot(0), Slot::Console(0));
    assert_eq!(v.read(&mut files, 0, &mut b), Err(VfsError::Console(0)));
    assert_eq!(v.write(&mut files, 1, b"x"), Err(VfsError::Console(1)));

    // ...which serves them from the console terminal.
    t.console_input(b"ls\r", 0, &mut log);
    assert_eq!(t.read(1, &h, &mut b, 0, &mut log), Ok(3));
    assert_eq!(&b[..3], b"ls\n");
    assert_eq!(t.write(1, &h, b"a\n", 0, &mut log), Ok(2));
    let mut out = [0u8; 16];
    let n = t.console_output(&mut out);
    assert_eq!(&out[..n], b"ls\r\na\r\n", "echo then ONLCR output");

    // dup2 of a console slot stays a console stream (F01) and the same terminal here.
    assert_eq!(v.dup2(&mut files, 0, 5), Ok(5));
    assert_eq!(v.read(&mut files, 5, &mut b), Err(VfsError::Console(0)));
    assert!(log.take().is_empty());
}

#[test]
fn open_flag_words_from_f01() {
    assert_eq!(OpenFlags::from_open(O_RDWR), OpenFlags::default());
    let fl = OpenFlags::from_open(O_RDWR | O_NOCTTY | O_NONBLOCK);
    assert!(fl.noctty && fl.nonblock);

    // Negative control: O_NOCTTY in the flag word keeps a session leader from acquiring.
    let mut t = Ttys::new();
    let mut log = Log::default();
    t.jobs.spawn(7, 0).unwrap();
    let h = t.open(7, Dev::Console, fl).unwrap();
    assert_eq!(t.jobs.ctty(7), None);
    let mut b = [0u8; 4];
    assert_eq!(
        t.read(7, &h, &mut b, 0, &mut log),
        Err(Error::Errno(EAGAIN)),
        "O_NONBLOCK with nothing typed"
    );
}
