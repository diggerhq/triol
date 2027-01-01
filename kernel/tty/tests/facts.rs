//! Interface facts: ioctl numbers, struct layouts and defaults, against vectors/facts.txt.
use tirol_tty::consts::*;
use tirol_tty::{Termios, Winsize};

fn value(name: &str) -> Option<u64> {
    Some(match name {
        "TIOCGETA" => TIOCGETA as u64,
        "TIOCSETA" => TIOCSETA as u64,
        "TIOCSETAW" => TIOCSETAW as u64,
        "TIOCSETAF" => TIOCSETAF as u64,
        "TIOCGWINSZ" => TIOCGWINSZ as u64,
        "TIOCSWINSZ" => TIOCSWINSZ as u64,
        "TIOCSPGRP" => TIOCSPGRP as u64,
        "TIOCGPGRP" => TIOCGPGRP as u64,
        "TIOCSCTTY" => TIOCSCTTY as u64,
        "TIOCNOTTY" => TIOCNOTTY as u64,
        "TIOCPTYGRANT" => TIOCPTYGRANT as u64,
        "TIOCPTYUNLK" => TIOCPTYUNLK as u64,
        "TIOCPTYGNAME" => TIOCPTYGNAME as u64,
        "TIOCFLUSH" => TIOCFLUSH as u64,
        "TIOCOUTQ" => TIOCOUTQ as u64,
        "TIOCSTI" => TIOCSTI as u64,
        "TIOCGSID" => TIOCGSID as u64,
        "FIONREAD" => FIONREAD as u64,
        "FIONBIO" => FIONBIO as u64,
        "sizeof_termios" => TERMIOS_SIZE as u64,
        "sizeof_winsize" => WINSIZE_SIZE as u64,
        "TTYDEF_IFLAG" => TTYDEF_IFLAG,
        "TTYDEF_OFLAG" => TTYDEF_OFLAG,
        "TTYDEF_LFLAG" => TTYDEF_LFLAG,
        "TTYDEF_CFLAG" => TTYDEF_CFLAG,
        "ICANON" => ICANON,
        "ECHO" => ECHO,
        "ISIG" => ISIG,
        "IEXTEN" => IEXTEN,
        "TOSTOP" => TOSTOP,
        "ICRNL" => ICRNL,
        "OPOST" => OPOST,
        "VMIN" => VMIN as u64,
        "VTIME" => VTIME as u64,
        "VINTR" => VINTR as u64,
        _ => return None,
    })
}

#[test]
fn facts_vector() {
    let text = include_str!("../vectors/facts.txt");
    let mut n = 0;
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let f: Vec<&str> = line.split_whitespace().collect();
        let want = u64::from_str_radix(f[1].trim_start_matches("0x"), 16).unwrap();
        let got = value(f[0]).unwrap_or_else(|| panic!("unknown fact {}", f[0]));
        assert_eq!(got, want, "{}", f[0]);
        n += 1;
    }
    assert!(n >= 30);
}

#[test]
fn termios_layout() {
    let mut t = Termios::TTYDEF;
    t.iflag = 0x0102030405060708;
    t.ospeed = 38400;
    let b = t.to_bytes();
    assert_eq!(&b[0..8], &0x0102030405060708u64.to_le_bytes());
    assert_eq!(b[32 + VINTR], 0x03);
    assert_eq!(b[32 + VEOF], 0x04);
    assert_eq!(&b[52..56], &[0, 0, 0, 0]);
    assert_eq!(&b[64..72], &38400u64.to_le_bytes());
    let mut b2 = b;
    b2[53] = 0xaa; // padding is ignored
    assert_eq!(Termios::from_bytes(&b2), t);
    let w = Winsize {
        row: 24,
        col: 80,
        xpixel: 1,
        ypixel: 2,
    };
    assert_eq!(w.to_bytes(), [24, 0, 80, 0, 1, 0, 2, 0]);
    assert_eq!(Winsize::from_bytes(&w.to_bytes()), w);
}

#[test]
fn ioc_len_matches_encoding() {
    assert_eq!(ioc_len(TIOCGETA), 72);
    assert_eq!(ioc_len(TIOCPTYGNAME), 128);
    assert_eq!(ioc_len(TIOCSCTTY), 0);
}
