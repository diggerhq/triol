#!/usr/bin/env python3
"""Negative controls: plant one bug at a time in a copy of the crate; the tests must fail.

Each mutant replaces one exact snippet of src/. A snippet that is not found exactly once,
or a mutant that does not build, is a failure: that control would prove nothing.
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))

MUTANTS = [
    ("undefined spawn flags rejected with EINVAL (xnu ignores them)",
     "src/attr.rs",
     "        for (bit, what) in KNOWN_UNIMPLEMENTED {",
     "        if self.flags & UNDEFINED != 0 {\n            return Err(crate::errno::Errno::EINVAL.into());\n        }\n        for (bit, what) in KNOWN_UNIMPLEMENTED {"),
    ("an undefined bit drops the known flags beside it",
     "src/attr.rs",
     "        self.flags & f != 0",
     "        self.flags & UNDEFINED == 0 && self.flags & f != 0"),
    ("known-unimplemented flags silently accepted",
     "src/attr.rs",
     "                return Err(Error::Unsupported(what));",
     "                let _ = what;"),
    ("nonzero sigmask silently accepted",
     "src/attr.rs",
     "self.sigmask & !SIGCANTMASK != 0",
     "self.sigmask & !SIGCANTMASK == 0xdead_beef"),
    ("'#' does not end the #! line",
     "src/image.rs",
     "    c == b'\\n' || c == b'#'",
     "    c == b'\\n'"),
    ("nested interpreter allowed",
     "src/image.rs",
     "    if page[0] != b'#' || page[1] != b'!' || interpreted {",
     "    let _ = interpreted;\n    if page[0] != b'#' || page[1] != b'!' {"),
    ("trailing blanks kept on the #! line",
     "src/image.rs",
     "    while end > start && blank(page[end - 1]) {",
     "    while end > start && false && blank(page[end - 1]) {"),
    ("Linux #!: one argument for the rest of the line",
     "src/image.rs",
     "    for tok in line.split(|c| blank(*c)).filter(|t| !t.is_empty()) {",
     "    for tok in line.splitn(2, |c| blank(*c)).filter(|t| !t.is_empty()) {"),
    ("script path not passed to the interpreter",
     "src/lib.rs",
     "                argv_out[t] = path;",
     "                argv_out[t] = argv.first().copied().unwrap_or(path);"),
    ("spawned child without P_EXEC",
     "src/lib.rs",
     "        e.pgid = p.pgid;\n        e.sid = p.sid;\n        e.exec = true;",
     "        e.pgid = p.pgid;\n        e.sid = p.sid;"),
    ("RESETIDS uses effective ids",
     "src/lib.rs",
     "            Cred::of(p.cred.ruid, p.cred.rgid)",
     "            Cred::of(p.cred.uid, p.cred.gid)"),
    ("failed SETPGROUP/SETSID leaves the child running",
     "src/lib.rs",
     "            lc.discard(parent, child);\n            self.ents[ci] = NONE;\n            return Err(x);",
     "            let _ = x;"),
    ("SETEXEC checks group changes only after the exec",
     "src/lib.rs",
     "        self.ents = saved;\n        pre?;",
     "        self.ents = saved;\n        let _ = pre;"),
    ("setpgid ignores P_EXEC",
     "src/lib.rs",
     "            if self.ents[ti].exec {",
     "            if false {"),
    ("setpgid across sessions allowed",
     "src/lib.rs",
     "            if self.ents[ti].sid != self.ents[ci].sid {",
     "            if false {"),
    ("setpgid may join a group of another session",
     "src/lib.rs",
     "                Some(s) if s == self.ents[ci].sid => {}",
     "                Some(_) => {}"),
    ("setsid by a group leader allowed",
     "src/lib.rs",
     "        if self.ents[i].pgid == cur || self.pgrp_session(cur).is_some() {",
     "        if self.pgrp_session(cur).is_some() && self.ents[i].pgid != cur {"),
    ("CLOEXEC_DEFAULT keeps every descriptor",
     "src/lib.rs",
     "        if open[fd] && !keep[fd] {",
     "        if open[fd] && !keep[fd] && false {"),
    ("CLOEXEC_DEFAULT ignores DUP2 targets",
     "src/lib.rs",
     "            FileAction::Dup2 { to, .. } => {\n                if let Some(i) = ix(to) {\n                    open[i] = true;\n                    keep[i] = true;",
     "            FileAction::Dup2 { to, .. } => {\n                if let Some(i) = ix(to) {\n                    open[i] = true;"),
    ("listpids oldest first",
     "src/info.rs",
     "                core::cmp::Reverse(if e.zseq != 0 { e.zseq } else { e.seq }),",
     "                if e.zseq != 0 { e.zseq } else { e.seq },"),
    ("pidinfo finds zombies without arg",
     "src/info.rs",
     "        let findzomb = arg != 0 && flavor != PROC_PIDPATHINFO;",
     "        let findzomb = flavor != PROC_PIDPATHINFO;"),
    ("full bsdinfo of another user allowed",
     "src/info.rs",
     "            if c.uid != 0 && c.uid != self.ents[i].cred.uid {",
     "            if c.uid == 0xffff && c.uid != self.ents[i].cred.uid {"),
    ("pbi_comm not NUL-terminated at MAXCOMLEN - 1",
     "src/info.rs",
     "        let comm_n = name.len().min(MAXCOMLEN - 1);",
     "        let comm_n = name.len().min(MAXCOMLEN);"),
    ("pbi_pgid at the wrong offset",
     "src/info.rs",
     "                put32(b, 100, e.pgid as u32);",
     "                put32(b, 104, e.pgid as u32);"),
]


def main():
    target = os.environ.get("CARGO_TARGET_DIR", os.path.join(HERE, "target"))
    env = {**os.environ, "CARGO_TARGET_DIR": os.path.join(os.path.abspath(target), "mutants")}
    failed = []
    with tempfile.TemporaryDirectory() as tmp:
        work = os.path.join(tmp, "spawn")
        # Fresh mtimes: with copied ones cargo may reuse the last mutant's build.
        shutil.copytree(HERE, work, ignore=shutil.ignore_patterns("target", "evidence", "f06"),
                        copy_function=shutil.copy)
        quiet = dict(cwd=work, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if subprocess.run(["cargo", "test", "--quiet", "--locked"], **quiet).returncode != 0:
            print("UNMUTATED COPY FAILS: controls would prove nothing")
            return 1
        print("unmutated copy passes")
        for title, path, old, new in MUTANTS:
            f = os.path.join(work, path)
            orig = open(f).read()
            if orig.count(old) != 1:
                print(f"MUTANT SNIPPET NOT FOUND ONCE: {title}")
                failed.append(title)
                continue
            open(f, "w").write(orig.replace(old, new))
            built = subprocess.run(["cargo", "test", "--quiet", "--locked", "--no-run"], **quiet)
            r = subprocess.run(["cargo", "test", "--quiet", "--locked"], **quiet) if built.returncode == 0 else None
            open(f, "w").write(orig)
            if r is None:
                print(f"DOES NOT BUILD: {title}")
                failed.append(title)
                continue
            verdict = "caught" if r.returncode != 0 else "SURVIVED"
            print(f"{verdict}: {title}")
            if r.returncode == 0:
                failed.append(title)
    print(f"{len(MUTANTS) - len(failed)}/{len(MUTANTS)} mutants caught")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
