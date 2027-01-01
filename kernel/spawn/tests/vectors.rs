//! Replays vectors/attr.tsv and vectors/shebang.tsv.
mod common;
use common::*;
use tirol_spawn::*;

fn rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('\t').map(str::to_string).collect())
        .collect()
}

fn unescape(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            match b[i + 1] {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'\\' => out.push(b'\\'),
                b'x' => {
                    out.push(u8::from_str_radix(&s[i + 2..i + 4], 16).unwrap());
                    i += 2;
                }
                c => panic!("escape {c}"),
            }
            i += 2;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn outcome<T>(r: &Result<T>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(Error::Errno(e)) => format!("{e:?}"),
        Err(Error::Unsupported(w)) => format!("unsupported:{w}"),
    }
}

#[test]
fn attr_vectors() {
    let v = rows(include_str!("../vectors/attr.tsv"));
    assert!(v.len() >= 20);
    for r in v {
        let flags = u16::from_str_radix(r[0].trim_start_matches("0x"), 16).unwrap();
        let mut sys = Sys::new();
        let before = sys.lc.procs.len();
        let res = sys.spawn(1, "/bin/true", &["true"], &Attr::flags(flags));
        assert_eq!(outcome(&res), r[1], "flags {:#06x} ({})", flags, r[2]);
        match res {
            Ok(pid) => {
                assert_eq!(sys.lc.procs.len(), before + 1);
                assert_eq!(sys.lc.state(pid), PState::Live);
            }
            // A refused spawn leaves no child behind.
            Err(_) => assert_eq!(sys.lc.procs.len(), before, "{}", r[2]),
        }
    }
}

#[test]
fn shebang_vectors() {
    let v = rows(include_str!("../vectors/shebang.tsv"));
    assert!(v.len() >= 18);
    for r in v {
        let (name, line, expect) = (&r[0], &r[1], &r[2]);
        let line = line
            .replace("LONG510", &"a".repeat(512 - 10))
            .replace("FIT", &"a".repeat(511 - 10));
        let expect = expect.replace("FIT", &"a".repeat(511 - 10));
        let mut sys = Sys::new();
        let mut body = unescape(&line);
        if body.ends_with(b"\n") {
            body.extend_from_slice(b"echo body\n");
        }
        sys.lc.add("/s/t", &body, true);
        sys.lc.add("/s/nested", b"#!/bin/sh\n", true);
        sys.lc.add("/s/noexec", &arm64(), false);
        let res = sys.spawn(1, "/s/t", &["t", "a1", "a2"], &Attr::NONE);
        if expect.starts_with('/') {
            let pid = res.unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let want: Vec<&str> = expect.split('|').collect();
            assert_eq!(sys.last_argv(), want, "{name}");
            // The loader runs the interpreter; the name is the interpreter's.
            let (lp, path, _) = sys.lc.loads.last().unwrap();
            assert_eq!(*lp, pid);
            assert_eq!(path, want[0].as_bytes(), "{name}");
        } else {
            assert_eq!(outcome(&res), expect, "{name}");
            assert_eq!(sys.lc.procs.len(), 1, "{name}: no child");
        }
    }
}
