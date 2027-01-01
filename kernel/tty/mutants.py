#!/usr/bin/env python3
"""K14 mutation sweep: plant one bug at a time; the test suite must fail for each.

Run from anywhere: python3 -I kernel/tty/mutants.py
"""
import os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
MUTANTS = [
    ("src/dev.rs", "if let Some(s) = t.ld.input(b, now) {\n            if let Some(pg) = t.pgrp {",
     "if let Some(s) = t.ld.input(b, now) {\n            if let Some(pg) = t.session {",
     "^C signals the session leader's group instead of the foreground group"),
    ("src/dev.rs", "self.is_ctty(pid, id) && self.ttys[id as usize].pgrp != Some(p.pgid)",
     "self.is_ctty(pid, id) && false", "background jobs treated as foreground"),
    ("src/jobs.rs", "    pub fn orphaned(&self, pgid: Pid) -> bool {\n        !self",
     "    pub fn orphaned(&self, pgid: Pid) -> bool {\n        false && !self", "no group is ever orphaned"),
    ("src/dev.rs", "if !self.jobs.pgrp_exists_in(pgid, sid) {", "if false {",
     "tcsetpgrp accepts a group outside the session"),
    ("src/dev.rs", "cmd == TIOCSETAF, soft", "false, soft", "TCSAFLUSH keeps type-ahead"),
    ("src/dev.rs", "if !pt.unlocked {", "if false {", "slave opens before unlockpt"),
    ("src/ldisc.rs", "if iflag & ICRNL != 0 {\n                    c = b'\\n' as u16;",
     "if false {\n                    c = b'\\n' as u16;", "ICRNL ignored"),
    ("src/ldisc.rs", "            if lf & ISIG != 0 {\n                let sig", "            if true {\n                let sig",
     "signal characters act in raw mode"),
    ("src/ldisc.rs", "if !q && self.t.is_cc(VEOF, b) {\n                    break;",
     "if false {\n                    break;", "VEOF returned as data"),
    ("src/ldisc.rs", "self.output(if b == 0x7f { b'?' } else { b + b'@' });",
     "self.output(b);", "ECHOCTL echoes the raw byte"),
    ("src/ldisc.rs", "if self.t.has_l(FLUSHO) {\n            return true;\n        }\n        if !self.t.has_o(OPOST) {",
     "if self.t.has_l(FLUSHO) {\n            return true;\n        }\n        if false {", "OPOST off still maps NL to CRNL"),
    ("src/termios.rs", "b[32..52].copy_from_slice(&self.cc);", "b[33..53].copy_from_slice(&self.cc);",
     "c_cc at the wrong offset"),
    ("src/ldisc.rs", "if lf & NOFLSH == 0 {\n                        self.flush(", "if false {\n                        self.flush(",
     "signal characters keep the partial line"),
    ("src/dev.rs", "if t.ws != ws {", "if true {", "SIGWINCH on every TIOCSWINSZ"),
    ("src/dev.rs", "noctty: flags & tirol_vfs::consts::O_NOCTTY != 0,", "noctty: false,",
     "O_NOCTTY in an open(2) flag word ignored"),
    ("src/jobs.rs", "if target.execd {", "if false {", "setpgid on an exec'd child allowed"),
]

def main():
    env = dict(os.environ, CARGO_TARGET_DIR=os.environ.get("CARGO_TARGET_DIR", os.path.join(HERE, "target")))
    survived = []
    for path, old, new, what in MUTANTS:
        p = os.path.join(HERE, path)
        src = open(p).read()
        if src.count(old) != 1:
            print(f"STALE  {what}: pattern found {src.count(old)} times in {path}")
            survived.append(what)
            continue
        try:
            open(p, "w").write(src.replace(old, new))
            r = subprocess.run(["cargo", "test", "--locked", "-q"], cwd=HERE, env=env,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        finally:
            open(p, "w").write(src)
        status = "killed" if r.returncode != 0 else "SURVIVED"
        print(f"{status:8} {what}")
        if r.returncode == 0:
            survived.append(what)
    print(f"{len(MUTANTS) - len(survived)}/{len(MUTANTS)} mutants killed")
    sys.exit(1 if survived else 0)

if __name__ == "__main__":
    main()
