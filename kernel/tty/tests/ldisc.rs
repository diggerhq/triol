//! Line discipline behaviour on its own (no processes).
use tirol_tty::consts::*;
use tirol_tty::ldisc::{Ldisc, Read};

fn typed(ld: &mut Ldisc, s: &[u8]) -> Vec<u8> {
    let mut sigs = vec![];
    for &b in s {
        if let Some(x) = ld.input(b, 0) {
            sigs.push(x);
        }
    }
    sigs
}
fn out(ld: &mut Ldisc) -> Vec<u8> {
    let mut b = [0u8; 4096];
    let n = ld.take_output(&mut b);
    b[..n].to_vec()
}
fn read(ld: &mut Ldisc, n: usize) -> Read {
    let mut b = vec![0u8; n];
    ld.read(&mut b, 0)
}
fn read_bytes(ld: &mut Ldisc, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    match ld.read(&mut b, 0) {
        Read::Done(k) => b[..k].to_vec(),
        r => panic!("blocked: {r:?}"),
    }
}

#[test]
fn canonical_line_with_echo_and_crnl() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"ls -l");
    assert_eq!(
        read(&mut ld, 64),
        Read::Block { until: None },
        "no line yet"
    );
    typed(&mut ld, b"\r");
    assert_eq!(out(&mut ld), b"ls -l\r\n");
    assert_eq!(read_bytes(&mut ld, 64), b"ls -l\n");
}

#[test]
fn erase_kill_werase() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"abc\x7f");
    assert_eq!(out(&mut ld), b"abc\x08 \x08");
    typed(&mut ld, b"d foo bar\x17");
    assert_eq!(out(&mut ld), b"d foo bar\x08 \x08\x08 \x08\x08 \x08");
    typed(&mut ld, b"\n");
    out(&mut ld);
    assert_eq!(read_bytes(&mut ld, 64), b"abd foo \n");
    // ECHOKE: kill rubs out the whole line.
    typed(&mut ld, b"xyz\x15");
    assert_eq!(out(&mut ld), b"xyz\x08 \x08\x08 \x08\x08 \x08");
    typed(&mut ld, b"ok\n");
    out(&mut ld);
    assert_eq!(read_bytes(&mut ld, 64), b"ok\n");
}

#[test]
fn erase_control_char_rubs_two_columns() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"a\x16\x01");
    assert_eq!(out(&mut ld), b"a^\x08^A");
    typed(&mut ld, b"\x7f");
    assert_eq!(out(&mut ld), b"\x08 \x08\x08 \x08");
}

#[test]
fn eof_semantics() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"\x04");
    assert_eq!(out(&mut ld), b"^D\x08\x08");
    assert_eq!(
        read(&mut ld, 64),
        Read::Done(0),
        "^D on an empty line is end of file"
    );
    typed(&mut ld, b"ab\x04");
    out(&mut ld);
    assert_eq!(
        read_bytes(&mut ld, 64),
        b"ab",
        "^D mid-line returns the line without it"
    );
    // A quoted ^D is data.
    typed(&mut ld, b"\x16\x04\n");
    assert_eq!(read_bytes(&mut ld, 64), b"\x04\n");
}

#[test]
fn signal_chars_flush_and_echo() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"partial");
    out(&mut ld);
    assert_eq!(typed(&mut ld, b"\x03"), vec![SIGINT]);
    assert_eq!(out(&mut ld), b"^C");
    typed(&mut ld, b"\n");
    assert_eq!(
        read_bytes(&mut ld, 64),
        b"\n",
        "^C flushed the partial line"
    );
    assert_eq!(typed(&mut ld, b"\x1c"), vec![SIGQUIT]);
    assert_eq!(typed(&mut ld, b"\x1a"), vec![SIGTSTP]);
    assert_eq!(typed(&mut ld, b"\x14"), vec![SIGINFO]);
    ld.t.lflag &= !ISIG;
    assert!(typed(&mut ld, b"\x03\x1a").is_empty());
}

#[test]
fn raw_mode_passes_everything() {
    let mut ld = Ldisc::new();
    let mut t = ld.t;
    t.make_raw();
    ld.set_attr(&t, true, false);
    assert!(typed(&mut ld, b"\x03\x1a\r\x7f\x1b[A").is_empty());
    assert_eq!(out(&mut ld), b"", "no echo in raw mode");
    assert_eq!(read_bytes(&mut ld, 1), b"\x03", "VMIN=1 returns one key");
    assert_eq!(read_bytes(&mut ld, 64), b"\x1a\r\x7f\x1b[A");
    ld.write(b"a\nb");
    assert_eq!(out(&mut ld), b"a\nb", "no OPOST: no CR added");
}

#[test]
fn vmin_vtime() {
    let mut ld = Ldisc::new();
    let mut t = ld.t;
    t.make_raw();
    t.cc[VMIN] = 0;
    t.cc[VTIME] = 5;
    ld.set_attr(&t, false, false);
    let mut b = [0u8; 8];
    assert_eq!(ld.read(&mut b, 100), Read::Block { until: Some(105) });
    assert_eq!(ld.read(&mut b, 105), Read::Done(0), "timer expired");
    ld.input(b'x', 106);
    assert_eq!(ld.read(&mut b, 106), Read::Done(1));
    // MIN 3, TIME 2: inter-byte timer.
    t.cc[VMIN] = 3;
    t.cc[VTIME] = 2;
    ld.set_attr(&t, false, false);
    assert_eq!(ld.read(&mut b, 200), Read::Block { until: None });
    ld.input(b'a', 200);
    assert_eq!(ld.read(&mut b, 201), Read::Block { until: Some(202) });
    assert_eq!(ld.read(&mut b, 202), Read::Done(1));
    // MIN 0 TIME 0: poll.
    t.cc[VMIN] = 0;
    t.cc[VTIME] = 0;
    ld.set_attr(&t, false, false);
    assert_eq!(ld.read(&mut b, 300), Read::Done(0));
}

#[test]
fn leaving_and_entering_canonical_mode() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"one\ntw");
    let mut t = ld.t;
    t.lflag &= !ICANON;
    ld.set_attr(&t, false, false);
    assert_eq!(
        read_bytes(&mut ld, 64),
        b"one\ntw",
        "lines and the partial line are readable raw"
    );
    typed(&mut ld, b"x\ny");
    t.lflag |= ICANON;
    ld.set_attr(&t, false, false);
    assert_eq!(read_bytes(&mut ld, 64), b"x\n");
    assert_eq!(read(&mut ld, 64), Read::Block { until: None });
}

#[test]
fn tcsaflush_discards_typeahead() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"typeahead\n");
    let t = ld.t;
    ld.set_attr(&t, true, false);
    assert_eq!(read(&mut ld, 64), Read::Block { until: None });
}

#[test]
fn flow_control() {
    let mut ld = Ldisc::new();
    ld.t.iflag &= !IXANY;
    typed(&mut ld, b"\x13");
    ld.write(b"held");
    assert_eq!(out(&mut ld), b"", "^S stops output");
    typed(&mut ld, b"\x11");
    assert_eq!(out(&mut ld), b"held");
    ld.t.iflag |= IXANY;
    typed(&mut ld, b"\x13");
    typed(&mut ld, b"k");
    ld.write(b"go");
    assert_eq!(out(&mut ld), b"kgo", "IXANY restarts on any key");
}

#[test]
fn output_processing() {
    let mut ld = Ldisc::new();
    ld.t.oflag |= OXTABS;
    ld.write(b"ab\tc\n");
    assert_eq!(out(&mut ld), b"ab      c\r\n");
    ld.t.oflag = OPOST | OCRNL;
    ld.write(b"\r");
    assert_eq!(out(&mut ld), b"\n");
}

#[test]
fn utf8_erase_removes_whole_character() {
    let mut ld = Ldisc::new();
    ld.t.iflag |= IUTF8;
    typed(&mut ld, "aé".as_bytes());
    out(&mut ld);
    typed(&mut ld, b"\x7f\n");
    assert_eq!(read_bytes(&mut ld, 64), b"a\n");
    ld.t.iflag &= !IUTF8;
    typed(&mut ld, "aé\x7f\n".as_bytes());
    assert_eq!(
        read_bytes(&mut ld, 64),
        b"a\xc3\n",
        "without IUTF8 one byte goes"
    );
}

#[test]
fn erase_after_interleaved_output_retypes() {
    let mut ld = Ldisc::new();
    typed(&mut ld, b"ab");
    ld.write(b"MSG\n");
    out(&mut ld);
    typed(&mut ld, b"\x7f");
    assert_eq!(
        out(&mut ld),
        b"^R\r\na",
        "line is reprinted after foreign output"
    );
}

#[test]
fn overflow_rings_bell() {
    let mut ld = Ldisc::new();
    for _ in 0..1100 {
        ld.input(b'x', 0);
    }
    let o = out(&mut ld);
    assert!(o.ends_with(b"\x07"), "IMAXBEL");
    typed(&mut ld, b"\x15\n");
}
