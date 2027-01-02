#!/usr/bin/env python3
"""Planted-bug controls: each L09_MUTANT_* build must FAIL the pinned guest transcript.

Usage: mutants.py KERNEL_TARGET_DIR   (needs clang, ld.lld, cargo, qemu-system-aarch64)
A mutant that still matches vectors/guest-transcript.txt means the test cannot catch
that bug; the script then exits 1.
"""
import os, subprocess, sys

here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
tdir = os.path.abspath(sys.argv[1])
T = "aarch64-unknown-none-softfloat"
MUTANTS = {
    "NO_FORWARDING": "the byref copy leaves the stack forwarding pointer on the stack (the brief's negative control)",
    "NO_COPY_HELPER": "_Block_copy skips the descriptor's copy helper",
    "BYREF_LEAK": "__block variables on the heap are never released",
    "NO_REFCOUNT": "_Block_copy of a heap block does not add a reference",
    "NO_RETAIN": "captured objects are not retained through the ARC hook",
}
bad = []
for m, why in MUTANTS.items():
    gdir = os.path.join(tdir, "mutant-" + m)
    subprocess.run([os.path.join(here, "tools/build_guest.sh"), gdir, f"-DL09_MUTANT_{m}"], check=True)
    env = dict(os.environ, L09_GUEST_DIR=gdir)
    subprocess.run(["cargo", "build", "--locked", "--quiet", "--manifest-path",
                    os.path.join(here, "guest/Cargo.toml"), "--target", T,
                    "--target-dir", os.path.join(gdir, "kernel")], check=True, env=env)
    k = os.path.join(gdir, "kernel", T, "debug", "tirol-blocks-guest")
    r = subprocess.run([sys.executable, "-I", os.path.join(here, "tools/run.py"), k,
                        "--expect", os.path.join(here, "vectors/guest-transcript.txt"),
                        "--decoded", os.path.join(gdir, "decoded.txt")],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    fails = [l for l in open(os.path.join(gdir, "decoded.txt")) if "FAIL" in l]
    # The run itself must show the bug (a FAIL line, a harness abort, or a positive launch
    # that faults or dies on a signal), not only a transcript diff.
    seen = bool(fails) or any("harness:" in l or l.startswith(("T0 FAULT 1", "T0 FAULT 2", "T0 SIGNAL"))
                              for l in open(os.path.join(gdir, "decoded.txt")))
    if not fails:
        fails = [l for l in open(os.path.join(gdir, "decoded.txt")) if l.startswith(("T0 FAULT 1", "T0 FAULT 2"))]
    print(f"mutant {m}: {'caught' if r.returncode and seen else 'MISSED'} ({why})"
          + (f"; first: {fails[0].strip()}" if fails else ""))
    if r.returncode == 0 or not seen:
        bad.append(m)
if bad:
    print("mutants missed:", ", ".join(bad))
    sys.exit(1)
print(f"mutants: all {len(MUTANTS)} caught")
