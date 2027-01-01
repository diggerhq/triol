#!/usr/bin/env python3
"""Plant one scheduler bug at a time in a temporary copy of the crate and
require the host tests or the explorer to fail.

Run: python3 kernel/threads/mutants.py   (exit 1 if any mutant survives)
"""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
KERNEL = os.path.dirname(HERE)

MUTANTS = [
    ("wait ignores the value check (lost wakeup)", "src/sched.rs",
     "if !matches {\n            return Err(Error::Again);", "if false {\n            return Err(Error::Again);"),
    ("unpark before park leaves no permit", "src/sched.rs",
     "self.slots[slot as usize].permit = true;", ""),
    ("cancel does not interrupt a blocked thread", "src/sched.rs",
     "if let State::Blocked(w) = self.slots[slot as usize].state {", "if let (true, State::Blocked(w)) = (false, self.slots[slot as usize].state) {"),
    ("cancel flag ignored at cancellation points", "src/sched.rs",
     "if s.cancel {\n            s.cancel = false;", "if false {\n            s.cancel = false;"),
    ("exit does not wake the joiner", "src/sched.rs",
     "self.resume(j, Ok(Delivery::Joined(status)));", "let _ = j;"),
    ("teardown keeps resources", "src/sched.rs",
     "                self.release(slot);\n                self.free(slot);", "                let _ = self.slots[slot as usize].res.take();\n                self.free(slot);"),
    ("switch forgets to save the preempted context", "src/sched.rs",
     "return Pick::Switch { save, load: next };", "let _ = save;\n            return Pick::Switch { save: None, load: next };"),
    ("wake wakes the newest waiter", "src/sched.rs",
     ".min_by_key(|(_, s)| s.seq)", ".max_by_key(|(_, s)| s.seq)"),
    ("stale thread ids accepted", "src/sched.rs",
     "if s.state == State::Free || s.gen != tid.gen {", "if s.state == State::Free {"),
    ("tick never preempts", "src/sched.rs",
     "if self.ticks < self.quantum || self.q_len == 0 {", "if true {"),
    ("spawn past capacity reuses slot 0", "src/sched.rs",
     ".ok_or(Error::Full)? as u8;", ".unwrap_or(0) as u8;"),
    ("detached exit leaves a zombie", "src/sched.rs",
     "} else if s.detached {\n            self.free(cur);", "} else if s.detached {"),
]

def run(cmd, cwd):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True).returncode

def main():
    target = os.path.join(HERE, "target", "mutants")
    survived = 0
    with tempfile.TemporaryDirectory() as tmp:
        shutil.copytree(os.path.join(KERNEL, "traps"), os.path.join(tmp, "traps"),
                        ignore=shutil.ignore_patterns("target", "build"))
        crate = os.path.join(tmp, "threads")
        shutil.copytree(HERE, crate, ignore=shutil.ignore_patterns("target", "build", "qemu"))
        for name, rel, old, new in MUTANTS:
            path = os.path.join(crate, rel)
            orig = open(path).read()
            if orig.count(old) != 1:
                print(f"BROKEN mutant {name!r}: pattern found {orig.count(old)} times")
                survived += 1
                continue
            open(path, "w").write(orig.replace(old, new))
            env_cmd = ["cargo", "test", "-q", "--offline", "--features", "std", "--target-dir", target]
            t = run(env_cmd, crate)
            e = run(["cargo", "run", "-q", "--offline", "--features", "std", "--bin", "explore",
                     "--target-dir", target, "--", "--bound", "4"], crate)
            open(path, "w").write(orig)
            if t == 0 and e == 0:
                print(f"SURVIVED {name}")
                survived += 1
            else:
                print(f"killed   {name} (tests={'fail' if t else 'pass'}, explorer={'fail' if e else 'pass'})")
    print(f"{len(MUTANTS) - survived}/{len(MUTANTS)} mutants killed")
    sys.exit(1 if survived else 0)

main()
