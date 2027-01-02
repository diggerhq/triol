#!/usr/bin/env python3
"""Negative controls for kernel/kevent-ext: plant one bug at a time in a copy
of the crate and require `cargo test --features std` (unit, scenario and
vector tests) to fail. Each mutant names the behavior it breaks. Exit 0 only
if every mutant is killed and the unmutated copy passes (the control for the
controls). The brief's own negative control (one dropped EVFILT_MACHPORT
wakeup) is the `drop-machport-wake` feature, checked by check.sh; the first
mutant below is its always-on form."""

import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ENG = "src/engine.rs"
ABI = "src/abi.rs"
CALLS = "src/calls.rs"

MUTANTS = [(ENG, *m) for m in [
    ("EVFILT_MACHPORT wakeups lost (port_changed does nothing)",
     "        if ports.queued(name).is_none_or(|n| n == 0) {\n            return;",
     "        if true {\n            return;"),
    ("no thread request for a workq/workloop event",
     "                if !q.requested {\n",
     "                if false {\n"),
    ("servicer does not re-post when events are left",
     "        if self.has_active(kq) {\n            self.notify(kq, wake);\n        }\n        n\n",
     "        n\n"),
    ("EV_UDATA_SPECIFIC ignored in the knote key",
     "(self.flags & abi::EV_UDATA_SPECIFIC != 0).then_some(self.udata)",
     "None"),
    ("leeway delays the timer past its deadline",
     "k.deadline = now.saturating_add(v);",
     "k.deadline = now.saturating_add(v).saturating_add(c.ext[1]);"),
    ("absolute timer re-fires (never disarmed)",
     "            k.fired = 1;\n            k.armed = false;",
     "            k.fired = 1;\n            k.deadline = k.deadline.saturating_add(1_000_000);"),
    ("NOTE_MACHTIME taken as nanoseconds",
     "_ => abi::mach_to_ns(d, numer, denom),",
     "_ => d,"),
    ("EV_VANISHED knotes silently removed on port death",
     "            if k.flags & abi::EV_VANISHED != 0 {\n                self.knotes[i].as_mut().unwrap().vanished = true;",
     "            if false {\n                self.knotes[i].as_mut().unwrap().vanished = true;"),
    ("empty workloops never destroyed",
     "        if matches!(q.target, Target::Workloop(_))\n",
     "        if false && matches!(q.target, Target::Workloop(_))\n"),
    ("MUST_NOT_EXIST ignored",
     "                    Some(s) if dynamic == abi::KEVENT_FLAG_DYNAMIC_KQ_MUST_NOT_EXIST => {",
     "                    Some(s) if false && dynamic == abi::KEVENT_FLAG_DYNAMIC_KQ_MUST_NOT_EXIST => {"),
    ("MACH_RCV_MSG does not receive (reports the count)",
     "                if k.rcv & abi::MACH_RCV_MSG != 0 {",
     "                if false {"),
    ("hooks activate in slot order, not creation order",
     "idx.sort_unstable_by_key(|&i| self.knotes[i].map_or(u64::MAX, |k| k.born));",
     "idx.sort_unstable_by_key(|&i| i);"),
    ("closing a kqueue descriptor keeps its K04 kqueue",
     "        if let Some(kq) = self.kq_of(Target::Fd(fd)) {\n            self.destroy_kq(kq, wake);",
     "        if let Some(kq) = None::<u8> {\n            self.destroy_kq(kq, wake);"),
    ("DISPATCH does not disable after delivery",
     "                    let k = self.knotes[i].as_mut().unwrap();\n                    k.enabled = false;",
     "                    let k = self.knotes[i].as_mut().unwrap();\n                    k.enabled = true;"),
    ("workq calls wait instead of going to thread requests",
     "                    Some(s) => Ok((s, true)),\n                    None => Ok((self.new_kq(Target::Workq)?, true)),",
     "                    Some(s) => Ok((s, false)),\n                    None => Ok((self.new_kq(Target::Workq)?, false)),"),
    ("RECEIPT entry carries the errno field wrong",
     "        data: e as i64,",
     "        data: 0,"),
    ("timer catch-up counts one expiration per advance",
     "let n = (now - k.deadline) / k.period + 1;",
     "let n = 1;"),
]] + [(ABI, *m) for m in [
    ("kevent_qos udata read from the kevent64 offset",
     "            udata: u64at(b, 16),\n            fflags: u32at(b, 24),",
     "            udata: u64at(b, 24),\n            fflags: u32at(b, 24),"),
]] + [(CALLS, *m) for m in [
    ("kevent_qos flags taken from the wrong register",
     "abi::SYS_KEVENT_QOS => (Form::Qos, Call::KeventQos { kq: a[0] as i32 }, a[7] as u32),",
     "abi::SYS_KEVENT_QOS => (Form::Qos, Call::KeventQos { kq: a[0] as i32 }, a[5] as u32),"),
]]


def run_tests(root, target):
    env = dict(os.environ, CARGO_TARGET_DIR=target)
    r = subprocess.run(["cargo", "test", "-q", "--offline", "--features", "std"],
                       cwd=root, env=env, capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def main():
    tmp = tempfile.mkdtemp(prefix="k04-mutants-")
    root = os.path.join(tmp, "kevent-ext")
    target = os.path.join(tmp, "target")
    shutil.copytree(HERE, root, ignore=shutil.ignore_patterns("target", "qemu"))
    # Path dependencies (F07, F01, F04 and theirs) resolve to the real,
    # unmodified siblings.
    for dep in ("events", "vfs", "tasks", "mach", "memory"):
        os.symlink(os.path.join(HERE, "..", dep), os.path.join(tmp, dep))
    files = sorted({m[0] for m in MUTANTS})
    clean_of = {}
    for f in files:
        with open(os.path.join(root, f)) as fh:
            clean_of[f] = fh.read()
    code, out = run_tests(root, target)
    if code != 0:
        print("control: unmutated copy FAILS\n" + out)
        return 1
    print("control: unmutated copy passes")
    survivors = 0
    for file, name, old, new in MUTANTS:
        path = os.path.join(root, file)
        clean = clean_of[file]
        if clean.count(old) != 1:
            print(f"mutant '{name}': pattern matches {clean.count(old)} times, fix mutants.py")
            return 1
        with open(path, "w") as f:
            f.write(clean.replace(old, new))
        code, out = run_tests(root, target)
        if "error[E" in out:
            print(f"mutant '{name}': does not compile, fix mutants.py\n{out[-2000:]}")
            return 1
        killed = code != 0
        survivors += not killed
        print(f"mutant '{name}': {'killed' if killed else 'SURVIVED'}")
        with open(path, "w") as f:
            f.write(clean)
    shutil.rmtree(tmp, ignore_errors=True)
    print(f"mutants: {len(MUTANTS) - survivors}/{len(MUTANTS)} killed")
    return 1 if survivors else 0


if __name__ == "__main__":
    sys.exit(main())
