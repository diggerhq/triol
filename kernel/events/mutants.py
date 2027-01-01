#!/usr/bin/env python3
"""Negative controls for kernel/events: plant one bug at a time in a copy of
the crate and require `cargo test --features std` to fail. Each mutant names
the behavior it breaks. Exit 0 only if every mutant is killed and the
unmutated copy passes (the control for the controls)."""

import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = "src/events.rs"
LAYER = "src/fdlayer.rs"

MUTANTS = [(SRC, *m) for m in [
    ("close hook keeps descriptor knotes (descriptor reuse)",
     "if matches!(k, Some(n) if n.ident == fd as u64\n",
     "if matches!(k, Some(n) if n.ident == fd as u64 && false\n"),
    ("wake only the newest waiter (lost wakes, wrong order)",
     ".min_by_key(|&i| self.waiters[i].seq);",
     ".max_by_key(|&i| self.waiters[i].seq);"),
    ("timeout not honored at its deadline",
     "if w.deadline.is_some_and(|d| d <= now) {",
     "if w.deadline.is_some_and(|d| d < now) {"),
    ("timeout wins over a ready event",
     "        if n > 0 {\n            self.waiters[i].live = false;\n            return Ok(Outcome::Done(n));\n        }\n        if w.deadline",
     "        if n > 0 && !w.deadline.is_some_and(|d| d <= now) {\n            self.waiters[i].live = false;\n            return Ok(Outcome::Done(n));\n        }\n        if w.deadline"),
    ("timer catch-up counts one expiration per advance",
     "let n = (now - k.deadline) / k.period + 1;",
     "let n = 1;"),
    ("CLEAR ignored on descriptor knotes (edge becomes level)",
     "stays = k.flags & abi::EV_CLEAR == 0;",
     "stays = true;"),
    ("readiness change does not wake poll waiters",
     "                self.activate(i, wake);\n            }\n        }\n        self.wake_where(",
     "                self.activate(i, wake);\n            }\n        }\n        if false { self.wake_where(",
     ),
    ("cancel leaves the wait live",
     "            Some(i) => {\n                self.waiters[i].live = false;\n                true",
     "            Some(_i) => {\n                true"),
    ("closing a kqueue does not fail its waiters",
     "                    w.gone = Some(EBADF);",
     "                    let _ = w;"),
    ("activate queues the knote without waking waiters (lost wakeup)",
     "        let q = k.kq;\n        self.wake_where(\n            wake,\n            |w| matches!(w, WaitKind::Kevent { kq, .. } if *kq == q),\n        );\n    }",
     "        let _ = (k.kq, wake);\n    }"),
    ("DISPATCH does not disable after delivery",
     "                    m.enabled = false;\n                    m.queued = None;",
     "                    m.queued = None;"),
]] + [(LAYER, *m) for m in [
    ("layer keeps the generation on close (reused F01 description matches old knote)",
     "self.gen[o] = self.gen[o].wrapping_add(1);",
     "self.gen[o] = self.gen[o];"),
    ("file read level ignores the offset",
     "data: size.saturating_sub(off) as i64,",
     "data: size as i64,"),
    ("file write does not report other descriptors on the file",
     "Ok((n, self.same_file(fd)))",
     "Ok((n, Changed::one(Some(fd))))"),
    ("pipe close does not report the other end",
     "Ok(Changed::one(peer))",
     "Ok(Changed::default())"),
]]

# Mutants that must be killed by one named test (cargo prints
# "---- <name> stdout ----" for each failing test), not just by any test.
KILLED_BY = {
    "activate queues the knote without waking waiters (lost wakeup)":
        "every_ordering_keeps_invariants",
}

# The poll-wake mutant needs its closing brace: patch the statement end too.
FIXUPS = {
    "readiness change does not wake poll waiters": (
        "if fds[..*n].contains(&fd)),\n        );\n    }\n\n    /// Queue knote",
        "if fds[..*n].contains(&fd)),\n        ); }\n    }\n\n    /// Queue knote"),
}


def run_tests(root, target):
    env = dict(os.environ, CARGO_TARGET_DIR=target)
    r = subprocess.run(["cargo", "test", "-q", "--offline", "--features", "std"],
                       cwd=root, env=env, capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def main():
    tmp = tempfile.mkdtemp(prefix="f07-mutants-")
    root = os.path.join(tmp, "events")
    target = os.path.join(tmp, "target")
    shutil.copytree(HERE, root, ignore=shutil.ignore_patterns("target", "qemu"))
    # The path dependency on F01 (../vfs) must resolve in the copy too.
    shutil.copytree(os.path.join(HERE, "..", "vfs"), os.path.join(tmp, "vfs"),
                    ignore=shutil.ignore_patterns("target"))
    clean_of = {}
    for f in (SRC, LAYER):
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
        text = clean.replace(old, new)
        if name in FIXUPS:
            a, b = FIXUPS[name]
            if text.count(a) != 1:
                print(f"mutant '{name}': fixup pattern not unique")
                return 1
            text = text.replace(a, b)
        with open(path, "w") as f:
            f.write(text)
        code, out = run_tests(root, target)
        if "error[E" in out:
            print(f"mutant '{name}': does not compile, fix mutants.py\n{out[-2000:]}")
            return 1
        killed = code != 0
        test = KILLED_BY.get(name)
        if killed and test and f"---- {test} stdout ----" not in out:
            print(f"mutant '{name}': failed, but not in {test}\n{out[-2000:]}")
            return 1
        survivors += not killed
        by = f" by {test}" if killed and test else ""
        print(f"mutant '{name}': {'killed' + by if killed else 'SURVIVED'}")
        with open(path, "w") as f:
            f.write(clean)
    shutil.rmtree(tmp, ignore_errors=True)
    print(f"mutants: {len(MUTANTS) - survivors}/{len(MUTANTS)} killed")
    return 1 if survivors else 0


if __name__ == "__main__":
    sys.exit(main())
