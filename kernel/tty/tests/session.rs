//! Replays the scripted serial sessions in vectors/ against the console.
mod common;
use common::{hex, Log};
use tirol_tty::consts::*;
use tirol_tty::dev::{Dev, Handle, OpenFlags, Ttys, CONSOLE};
use tirol_tty::errno::Error;
use tirol_tty::Termios;

struct Session {
    t: Ttys,
    log: Log,
    h: Option<Handle>,
    saved: Vec<(i32, Termios)>,
    now: u64,
}

fn run(script: &str) -> Result<usize, String> {
    let mut s = Session {
        t: Ttys::new(),
        log: Log::default(),
        h: None,
        saved: vec![],
        now: 0,
    };
    let mut steps = 0;
    for (no, line) in script.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        let at = |m: String| format!("line {}: {line}: {m}", no + 1);
        let num = |i: usize| f[i].parse::<i32>().map_err(|e| at(e.to_string()));
        if f[0] != "sig"
            && !s.log.sent.is_empty()
            && matches!(f[0], "in" | "read" | "write" | "out")
        {
            return Err(at(format!("unexpected signals {:?}", s.log.sent)));
        }
        s.now += 1;
        let mut h = s.h.unwrap_or(Handle {
            tty: CONSOLE,
            side: tirol_tty::Side::Tty,
            via_ctty: false,
            nonblock: false,
        });
        match f[0] {
            "spawn" => {
                s.t.jobs
                    .spawn(num(1)?, num(2)?)
                    .map_err(|e| at(format!("{e:?}")))?
            }
            "setsid" => {
                s.t.jobs.setsid(num(1)?).map_err(|e| at(format!("{e:?}")))?;
            }
            "setpgid" => {
                s.t.jobs
                    .setpgid(num(1)?, num(2)?, num(3)?)
                    .map_err(|e| at(format!("{e:?}")))?
            }
            "open" => {
                s.h = Some(
                    s.t.open(num(1)?, Dev::Console, OpenFlags::default())
                        .map_err(|e| at(format!("{e:?}")))?,
                )
            }
            "mask" => {
                let p = num(1)?;
                s.t.jobs.set_stop_sigs(p, f[2] == "ttin", f[2] == "ttou");
            }
            "tcsetpgrp" => {
                let mut d = num(2)?.to_le_bytes();
                s.t.ioctl(num(1)?, &mut h, TIOCSPGRP, &mut d, s.now, &mut s.log)
                    .map_err(|e| at(format!("{e:?}")))?;
            }
            "in" => s.t.console_input(&hex(f[1]), s.now, &mut s.log),
            "out" => {
                let mut b = [0u8; 4096];
                let n = s.t.console_output(&mut b);
                let want = if f[1] == "-" { vec![] } else { hex(f[1]) };
                if b[..n] != want[..] {
                    return Err(at(format!("output {:02x?}", &b[..n])));
                }
            }
            "read" => {
                let mut b = vec![0u8; num(2)? as usize];
                let r = s.t.read(num(1)?, &h, &mut b, s.now, &mut s.log);
                let ok = match (f[3], r) {
                    ("BLOCK", Err(Error::Block { .. })) => true,
                    ("EOF", Ok(0)) => true,
                    ("EIO", Err(Error::Errno(5))) => true,
                    ("RESTART", Err(Error::Restart)) => true,
                    (x, Ok(n)) if x.len() % 2 == 0 && x.chars().all(|c| c.is_ascii_hexdigit()) => {
                        b[..n] == hex(x)[..]
                    }
                    _ => false,
                };
                if !ok {
                    return Err(at(format!("read gave {r:?} {:02x?}", b)));
                }
            }
            "write" => {
                let d = hex(f[2]);
                let r = s.t.write(num(1)?, &h, &d, s.now, &mut s.log);
                if r != Ok(d.len()) {
                    return Err(at(format!("write gave {r:?}")));
                }
            }
            "raw" | "restore" => {
                let pid = num(1)?;
                let mut d = [0u8; TERMIOS_SIZE];
                let t = if f[0] == "raw" {
                    s.t.ioctl(pid, &mut h, TIOCGETA, &mut d, s.now, &mut s.log)
                        .map_err(|e| at(format!("{e:?}")))?;
                    let old = Termios::from_bytes(&d);
                    s.saved.push((pid, old));
                    let mut t = old;
                    t.make_raw();
                    t
                } else {
                    let i = s
                        .saved
                        .iter()
                        .rposition(|x| x.0 == pid)
                        .ok_or_else(|| at("nothing saved".into()))?;
                    s.saved.remove(i).1
                };
                let mut d = t.to_bytes();
                s.t.ioctl(pid, &mut h, TIOCSETAF, &mut d, s.now, &mut s.log)
                    .map_err(|e| at(format!("{e:?}")))?;
            }
            "sig" => {
                let want = (f[1].chars().next().unwrap(), num(2)?, num(3)? as u8);
                if s.log.sent.first() != Some(&want) {
                    return Err(at(format!("signals were {:?}", s.log.sent)));
                }
                s.log.sent.remove(0);
            }
            op => return Err(at(format!("unknown op {op}"))),
        }
        steps += 1;
    }
    if !s.log.sent.is_empty() {
        return Err(format!("end: unchecked signals {:?}", s.log.sent));
    }
    let mut b = [0u8; 16];
    if s.t.console_output(&mut b) != 0 {
        return Err("end: unchecked console output".into());
    }
    Ok(steps)
}

#[test]
fn raw_mode_key_reader_session() {
    let r = run(include_str!("../vectors/raw-session.txt"));
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn negative_control_wrong_process_group_is_rejected() {
    let r = run(include_str!("../vectors/wrong-pgrp.txt"));
    let e = r.expect_err("a vector expecting ^C at the shell must fail");
    assert!(e.contains("signals were [('g', 20, 2)]"), "{e}");
}
