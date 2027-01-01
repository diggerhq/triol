//! `image::classify` directly: the exec switch decision before any loader sees the file.
use tirol_spawn::image::{classify, Kind};
use tirol_spawn::{Errno, Error};

#[test]
fn shebang_bounds() {
    // Trailing blanks are not part of the interpreter line.
    assert_eq!(
        classify(b"#!/bin/sh -e \t\n", false),
        Ok(Kind::Script { start: 2, end: 12 })
    );
    assert_eq!(
        classify(b"#! /bin/sh#x\n", false),
        Ok(Kind::Script { start: 3, end: 10 })
    );
}

#[test]
fn interpreter_may_not_be_a_script() {
    assert_eq!(
        classify(b"#!/bin/sh\n", false),
        Ok(Kind::Script { start: 2, end: 9 })
    );
    assert_eq!(
        classify(b"#!/bin/sh\n", true),
        Err(Error::Errno(Errno::ENOEXEC))
    );
    // A Mach-O interpreter is fine.
    let mut m = Vec::new();
    for w in [0xfeed_facfu32, 0x0100_000c, 0, 2] {
        m.extend_from_slice(&w.to_le_bytes());
    }
    assert_eq!(classify(&m, true), Ok(Kind::MachO));
}
