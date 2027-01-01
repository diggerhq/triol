//! Darwin arm64 interface facts for terminals: termios flag bits, `c_cc` indices, default
//! control characters, ioctl request numbers, signal numbers and errno values.
//!
//! Values are public interface facts (BSD/Darwin `<sys/termios.h>`, `<sys/ttycom.h>`,
//! `<sys/ttydefaults.h>`, `<sys/signal.h>`, `<sys/errno.h>`). Each group is checked by
//! `vectors/facts.txt` and, where a reference Mac capture exists, by `vectors/mac-*.txt`.

// ---- c_iflag ----
pub const IGNBRK: u64 = 0x0000_0001;
pub const BRKINT: u64 = 0x0000_0002;
pub const IGNPAR: u64 = 0x0000_0004;
pub const PARMRK: u64 = 0x0000_0008;
pub const INPCK: u64 = 0x0000_0010;
pub const ISTRIP: u64 = 0x0000_0020;
pub const INLCR: u64 = 0x0000_0040;
pub const IGNCR: u64 = 0x0000_0080;
pub const ICRNL: u64 = 0x0000_0100;
pub const IXON: u64 = 0x0000_0200;
pub const IXOFF: u64 = 0x0000_0400;
pub const IXANY: u64 = 0x0000_0800;
pub const IMAXBEL: u64 = 0x0000_2000;
pub const IUTF8: u64 = 0x0000_4000;

// ---- c_oflag ----
pub const OPOST: u64 = 0x0000_0001;
pub const ONLCR: u64 = 0x0000_0002;
pub const OXTABS: u64 = 0x0000_0004;
pub const ONOEOT: u64 = 0x0000_0008;
pub const OCRNL: u64 = 0x0000_0010;
pub const ONOCR: u64 = 0x0000_0020;
pub const ONLRET: u64 = 0x0000_0040;

// ---- c_cflag ----
pub const CIGNORE: u64 = 0x0000_0001;
pub const CSIZE: u64 = 0x0000_0300;
pub const CS5: u64 = 0x0000_0000;
pub const CS6: u64 = 0x0000_0100;
pub const CS7: u64 = 0x0000_0200;
pub const CS8: u64 = 0x0000_0300;
pub const CSTOPB: u64 = 0x0000_0400;
pub const CREAD: u64 = 0x0000_0800;
pub const PARENB: u64 = 0x0000_1000;
pub const PARODD: u64 = 0x0000_2000;
pub const HUPCL: u64 = 0x0000_4000;
pub const CLOCAL: u64 = 0x0000_8000;

// ---- c_lflag ----
pub const ECHOKE: u64 = 0x0000_0001;
pub const ECHOE: u64 = 0x0000_0002;
pub const ECHOK: u64 = 0x0000_0004;
pub const ECHO: u64 = 0x0000_0008;
pub const ECHONL: u64 = 0x0000_0010;
pub const ECHOPRT: u64 = 0x0000_0020;
pub const ECHOCTL: u64 = 0x0000_0040;
pub const ISIG: u64 = 0x0000_0080;
pub const ICANON: u64 = 0x0000_0100;
pub const ALTWERASE: u64 = 0x0000_0200;
pub const IEXTEN: u64 = 0x0000_0400;
pub const EXTPROC: u64 = 0x0000_0800;
pub const TOSTOP: u64 = 0x0040_0000;
pub const FLUSHO: u64 = 0x0080_0000;
pub const NOKERNINFO: u64 = 0x0200_0000;
pub const PENDIN: u64 = 0x2000_0000;
pub const NOFLSH: u64 = 0x8000_0000;

// ---- c_cc indices ----
pub const VEOF: usize = 0;
pub const VEOL: usize = 1;
pub const VEOL2: usize = 2;
pub const VERASE: usize = 3;
pub const VWERASE: usize = 4;
pub const VKILL: usize = 5;
pub const VREPRINT: usize = 6;
pub const VINTR: usize = 8;
pub const VQUIT: usize = 9;
pub const VSUSP: usize = 10;
pub const VDSUSP: usize = 11;
pub const VSTART: usize = 12;
pub const VSTOP: usize = 13;
pub const VLNEXT: usize = 14;
pub const VDISCARD: usize = 15;
pub const VMIN: usize = 16;
pub const VTIME: usize = 17;
pub const VSTATUS: usize = 18;
pub const NCCS: usize = 20;
/// `_POSIX_VDISABLE`: a `c_cc` slot holding this value matches no input byte.
pub const VDISABLE: u8 = 0xff;

// ---- tcsetattr actions ----
pub const TCSANOW: i32 = 0;
pub const TCSADRAIN: i32 = 1;
pub const TCSAFLUSH: i32 = 2;
/// Flag or-ed into the action: leave `c_cflag`, `c_ispeed`, `c_ospeed` alone.
pub const TCSASOFT: i32 = 0x10;

// ---- tcflush queue selectors (FREAD / FWRITE, as TIOCFLUSH takes them) ----
pub const FREAD: i32 = 0x0001;
pub const FWRITE: i32 = 0x0002;

// ---- defaults (ttydefaults.h) ----
pub const TTYDEF_IFLAG: u64 = BRKINT | ICRNL | IMAXBEL | IXON | IXANY;
pub const TTYDEF_OFLAG: u64 = OPOST | ONLCR;
pub const TTYDEF_LFLAG: u64 = ECHO | ICANON | ISIG | IEXTEN | ECHOE | ECHOKE | ECHOCTL;
pub const TTYDEF_CFLAG: u64 = CREAD | CS8 | HUPCL;
pub const TTYDEF_SPEED: u64 = 9600;

/// `c_cc` after `ttychars()`: ^D, off, off, DEL, ^W, ^U, ^R, (spare), ^C, ^\, ^Z, ^Y, ^Q,
/// ^S, ^V, ^O, MIN 1, TIME 0, ^T, (spare).
pub const TTYDEF_CC: [u8; NCCS] = [
    0x04, VDISABLE, VDISABLE, 0x7f, 0x17, 0x15, 0x12, VDISABLE, 0x03, 0x1c, 0x1a, 0x19, 0x11, 0x13,
    0x16, 0x0f, 1, 0, 0x14, VDISABLE,
];

// ---- ioctl request encoding (<sys/ioccom.h>) ----
pub const IOCPARM_MASK: u32 = 0x1fff;
pub const IOC_VOID: u32 = 0x2000_0000;
pub const IOC_OUT: u32 = 0x4000_0000;
pub const IOC_IN: u32 = 0x8000_0000;

pub const fn ioc(dir: u32, group: u8, num: u8, len: u32) -> u32 {
    dir | ((len & IOCPARM_MASK) << 16) | ((group as u32) << 8) | num as u32
}
/// Bytes the generic ioctl layer copies in (`IOC_IN`) and out (`IOC_OUT`) for `cmd`.
pub const fn ioc_len(cmd: u32) -> usize {
    ((cmd >> 16) & IOCPARM_MASK) as usize
}

/// `sizeof(struct termios)` on Darwin arm64 (`tcflag_t`, `speed_t` are `unsigned long`).
pub const TERMIOS_SIZE: usize = 72;
/// `sizeof(struct winsize)`.
pub const WINSIZE_SIZE: usize = 8;
/// Buffer TIOCPTYGNAME fills.
pub const PTYNAME_SIZE: usize = 128;

const T: u8 = b't';
const F: u8 = b'f';
pub const TIOCEXCL: u32 = ioc(IOC_VOID, T, 13, 0);
pub const TIOCNXCL: u32 = ioc(IOC_VOID, T, 14, 0);
pub const TIOCFLUSH: u32 = ioc(IOC_IN, T, 16, 4);
pub const TIOCGETA: u32 = ioc(IOC_OUT, T, 19, TERMIOS_SIZE as u32);
pub const TIOCSETA: u32 = ioc(IOC_IN, T, 20, TERMIOS_SIZE as u32);
pub const TIOCSETAW: u32 = ioc(IOC_IN, T, 21, TERMIOS_SIZE as u32);
pub const TIOCSETAF: u32 = ioc(IOC_IN, T, 22, TERMIOS_SIZE as u32);
pub const TIOCGETD: u32 = ioc(IOC_OUT, T, 26, 4);
pub const TIOCSETD: u32 = ioc(IOC_IN, T, 27, 4);
pub const TIOCPTYUNLK: u32 = ioc(IOC_VOID, T, 82, 0);
pub const TIOCPTYGNAME: u32 = ioc(IOC_OUT, T, 83, PTYNAME_SIZE as u32);
pub const TIOCPTYGRANT: u32 = ioc(IOC_VOID, T, 84, 0);
pub const TIOCDRAIN: u32 = ioc(IOC_VOID, T, 94, 0);
pub const TIOCSCTTY: u32 = ioc(IOC_VOID, T, 97, 0);
pub const TIOCGSID: u32 = ioc(IOC_OUT, T, 99, 4);
pub const TIOCSWINSZ: u32 = ioc(IOC_IN, T, 103, WINSIZE_SIZE as u32);
pub const TIOCGWINSZ: u32 = ioc(IOC_OUT, T, 104, WINSIZE_SIZE as u32);
pub const TIOCSTART: u32 = ioc(IOC_VOID, T, 110, 0);
pub const TIOCSTOP: u32 = ioc(IOC_VOID, T, 111, 0);
pub const TIOCNOTTY: u32 = ioc(IOC_VOID, T, 113, 0);
pub const TIOCSTI: u32 = ioc(IOC_IN, T, 114, 1);
pub const TIOCOUTQ: u32 = ioc(IOC_OUT, T, 115, 4);
pub const TIOCSPGRP: u32 = ioc(IOC_IN, T, 118, 4);
pub const TIOCGPGRP: u32 = ioc(IOC_OUT, T, 119, 4);
pub const FIONBIO: u32 = ioc(IOC_IN, F, 126, 4);
pub const FIONREAD: u32 = ioc(IOC_OUT, F, 127, 4);

/// TTYDISC, the only line discipline.
pub const TTYDISC: i32 = 0;

// ---- signals ----
pub const SIGHUP: u8 = 1;
pub const SIGINT: u8 = 2;
pub const SIGQUIT: u8 = 3;
pub const SIGTSTP: u8 = 18;
pub const SIGCONT: u8 = 19;
pub const SIGTTIN: u8 = 21;
pub const SIGTTOU: u8 = 22;
pub const SIGWINCH: u8 = 28;
pub const SIGINFO: u8 = 29;
