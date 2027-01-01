#!/usr/bin/env python3
"""L04 negative controls. Original, Apache-2.0. Stdlib only.

  python3 -I tools/mutants.py [--out DIR]

Each mutant plants one bug through tools/gen.py --mutant and runs tools/run.py on it. The
mutant must make the check fail, and the failure must come from the step named here (so a
mutant cannot be "caught" by an unrelated crash). no_carry is the ticket's negative control:
a stub that drops the carry-flag errno convention must be caught by the guest errno vector.
"""
import argparse
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

EXPECT = {
    "pipe_order": ["FAIL roundtrip_bsd_stub_shapes", "L04 T FAIL bsd ___pipe"],
    "fork_child": ["FAIL roundtrip_bsd_stub_shapes", "L04 T FAIL bsd ___fork"],
    "clock_x2": ["FAIL roundtrip_bsd_stub_shapes", "L04 T FAIL bsd ___gettimeofday"],
    "no_carry": ["FAIL roundtrip_bsd_stub_shapes", "L04 T FAIL errno_vector_write"],
    "wrong_nr": ["FAIL roundtrip_bsd_decoded_equals_table", "L04 T FAIL errno_vector_getpid"],
    "mach_sign": ["FAIL roundtrip_mach_stub_shapes", "L04 T FAIL mach _task_self_trap"],
    "carry_inverted": ["L04 T FAIL errno_vector_close"],
    "mig_id": ["L04 T FAIL mig_task_info_request_bytes_and_reply", "L04 T FAIL mig task_info"],
    "mig_reply_id": ["L04 T FAIL mig_host_info_reply_mismatch"],
    "errno_in_slot": ["L04 T FAIL errno_tsd_error_is_slot1_pointer", "L04 T FAIL errno_tsd_slot1_word_kept"],
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build", "mutants"))
    a = ap.parse_args()
    sys.path.insert(0, os.path.join(HERE, "tools"))
    import gen  # noqa: E402
    bad = []
    if sorted(gen.MUTANTS) != sorted(EXPECT):
        bad.append("mutant list differs from tools/gen.py")
    for m in sorted(EXPECT):
        out = os.path.join(a.out, m)
        p = subprocess.run([sys.executable, "-I", os.path.join(HERE, "tools/run.py"), "--out", out,
                            "--mutant", m, "--no-pin"], capture_output=True, text=True)
        text = p.stdout + p.stderr
        serials = ""
        for d in sorted(os.listdir(out)) if os.path.isdir(out) else []:
            s = os.path.join(out, d, "serial.txt")
            if d.startswith("guest-") and os.path.exists(s):
                serials += open(s).read()
        missing = [e for e in EXPECT[m] if e not in text and e not in serials]
        ok = p.returncode != 0 and "RESULT FAIL" in text and not missing
        print(("PASS " if ok else "FAIL ") + "mutant_caught_" + m + ("" if ok else ": rc=%d missing %s" % (p.returncode, missing)))
        if not ok:
            bad.append(m)
    print("RESULT %s" % ("PASS" if not bad else "FAIL " + " ".join(bad)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
