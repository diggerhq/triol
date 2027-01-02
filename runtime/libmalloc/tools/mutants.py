#!/usr/bin/env python3
"""Planted-bug controls: each L07_MUTANT_* build must FAIL the pinned guest transcript.

Usage: mutants.py KERNEL_TARGET_DIR   (needs clang, ld.lld, cargo, qemu-system-aarch64)
A mutant that still matches vectors/guest-transcript.txt means the test cannot catch
that bug; the script then exits 1.
"""
import os, subprocess, sys

here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
tdir = os.path.abspath(sys.argv[1])
T = "aarch64-unknown-none-softfloat"
MUTANTS = {
    "NO_OWNER_CHECK": "free of a pointer this zone does not own is accepted silently",
    "ENUM_SKIP_LAST": "the enumerator drops the last in-use block of each region",
    "GOOD_SIZE": "malloc_good_size undercounts by one quantum",
    "SIZE_REQUEST": "malloc_size reports the request class minus a quantum",
    "NO_COALESCE": "freed neighbours are not merged",
    "STATS": "statistics miss frees",
}
bad = []
for m, why in MUTANTS.items():
    gdir = os.path.join(tdir, "mutant-" + m)
    subprocess.run([os.path.join(here, "tools/build_guest.sh"), gdir, f"-DL07_MUTANT_{m}"], check=True)
    env = dict(os.environ, L07_GUEST_DIR=gdir)
    subprocess.run(["cargo", "build", "--locked", "--quiet", "--manifest-path",
                    os.path.join(here, "guest/Cargo.toml"), "--target", T,
                    "--target-dir", os.path.join(gdir, "kernel")], check=True, env=env)
    k = os.path.join(gdir, "kernel", T, "debug", "tirol-libmalloc-guest")
    r = subprocess.run([sys.executable, "-I", os.path.join(here, "tools/run.py"), k,
                        "--expect", os.path.join(here, "vectors/guest-transcript.txt"),
                        "--decoded", os.path.join(gdir, "decoded.txt")],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    fails = [l for l in open(os.path.join(gdir, "decoded.txt")) if "FAIL" in l]
    print(f"mutant {m}: {'caught' if r.returncode else 'MISSED'} ({why})"
          + (f"; first: {fails[0].strip()}" if fails else ""))
    if r.returncode == 0:
        bad.append(m)
if bad:
    print("mutants missed:", ", ".join(bad))
    sys.exit(1)
print(f"mutants: all {len(MUTANTS)} caught")
