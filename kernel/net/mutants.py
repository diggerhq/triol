#!/usr/bin/env python3
"""Negative controls for kernel/net: plant one bug at a time in a copy of the
crate and require `cargo test` to fail. Each mutant names the behavior it
breaks. Exit 0 only if every mutant is killed and the unmutated copy passes
(the control for the controls). The first is the ticket's negative control:
SIGPIPE and EPIPE swapped."""

import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))

MUTANTS = [
    ("src/sys.rs", "SIGPIPE/EPIPE swapped (signal only with SO_NOSIGPIPE)",
     "E::Errno(EPIPE) if !quiet => Fail::Sigpipe,",
     "E::Errno(EPIPE) if quiet => Fail::Sigpipe,"),
    ("src/sys.rs", "SO_NOSIGPIPE ignored",
     "let quiet = nosigpipe || flags & MSG_NOSIGNAL != 0;",
     "let quiet = flags & MSG_NOSIGNAL != 0;"),
    ("src/sys.rs", "rights without room are leaked, not closed",
     "                    self.release(files, *o);\n                    mflags |= MSG_CTRUNC;",
     "                    mflags |= MSG_CTRUNC;"),
    ("src/stack.rs", "last reference does not close the socket",
     "        k.refs -= 1;\n        if k.refs == 0 {",
     "        k.refs -= 1;\n        if k.refs == u16::MAX {"),
    ("src/stack.rs", "SO_NREAD reports the whole datagram queue",
     "            k.recs[k.rhead].len\n",
     "            k.rx.len\n"),
    ("src/stack.rs", "unix stream close does not stop the peer sending",
     "                        // Unix: the peer can no longer send.\n                        pk.cant_send = true;",
     "                        // Unix: the peer can no longer send.\n                        pk.eof = true;"),
    ("src/route.rs", "route lookup takes the shortest prefix",
     "best.is_none_or(|b| r.prefix > b.prefix)",
     "best.is_none_or(|b| r.prefix < b.prefix)"),
    ("src/route.rs", "rtm_pid not set to the caller",
     "            w.buf[16..20].copy_from_slice(&pid.to_le_bytes());",
     "            w.buf[16..20].copy_from_slice(&0i32.to_le_bytes());"),
]


def run_tests(root, target):
    env = dict(os.environ, CARGO_TARGET_DIR=target)
    r = subprocess.run(["cargo", "test", "-q", "--offline"],
                       cwd=root, env=env, capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def main():
    tmp = tempfile.mkdtemp(prefix="k06-mutants-")
    root = os.path.join(tmp, "kernel", "net")
    target = os.path.join(tmp, "target")
    # build/ holds the fetched F10 crate (path dependency); keep it.
    shutil.copytree(HERE, root, ignore=shutil.ignore_patterns("target", "qemu", "evidence"))
    shutil.copytree(os.path.join(HERE, "..", "vfs"), os.path.join(tmp, "kernel", "vfs"),
                    ignore=shutil.ignore_patterns("target"))
    code, out = run_tests(root, target)
    if code != 0:
        print("control: unmutated copy FAILS\n" + out)
        return 1
    print("control: unmutated copy passes")
    survivors = 0
    for file, name, old, new in MUTANTS:
        path = os.path.join(root, file)
        with open(path) as fh:
            clean = fh.read()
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
    adapter = os.path.join(root, "adapter")
    code, out = run_tests(adapter, target)
    if code:
        print("adapter control failed", out)
        return 1
    path = os.path.join(adapter, "src/lib.rs")
    with open(path) as fh:
        clean = fh.read()
    exact = ".find(|f| f.path == path)"
    if clean.count(exact) != 1:
        return 1
    with open(path, "w") as fh:
        fh.write(clean.replace(exact, ".find(|f| f.path.local.ip == path.local.ip && f.path.remote == path.remote)"))
    code, out = run_tests(adapter, target)
    if not code or "SYN-ACK must reach the matching client port" not in out:
        print("port mutant survived or failed elsewhere", out)
        return 1
    print("mutant ignoring local port killed by same_ips_different_ports")
    shutil.rmtree(tmp, ignore_errors=True)
    print(f"mutants: {len(MUTANTS) - survivors}/{len(MUTANTS)} killed")
    return 1 if survivors else 0


if __name__ == "__main__":
    sys.exit(main())
