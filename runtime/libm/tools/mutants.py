#!/usr/bin/env python3
"""L12 negative controls. Original, Apache-2.0.

  python3 -I tools/mutants.py [--out DIR]

Each mutant plants one rounding bug through tools/build.py --mutant (harness/mutant.c wraps the
musl function) and runs tools/run.py on that function's pinned 10^5 vector. The check must fail,
and from the step named here, so a mutant cannot be "caught" by an unrelated failure.

  cbrt_up_all       every cbrt result one ULP up          -> over the documented bound
  sin_up_sparse     ~1/1024 sin results one ULP up         -> pinned result line (hash) differs
  expf_down_sparse  ~1/1024 expf results one ULP down      -> pinned result line (hash) differs

The sparse ones are the ticket's negative control: an off-by-one-ULP change that may stay
inside the ULP bound is still flagged by the vector.
"""
import argparse
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

EXPECT = {
    "cbrt_up_all": ("cbrt", ["FAIL grade_within_documented_ulp", "FAIL pinned_result_lines"]),
    "sin_up_sparse": ("sin", ["FAIL pinned_result_lines"]),
    "expf_down_sparse": ("expf", ["FAIL pinned_result_lines"]),
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "build", "mutants"))
    ap.add_argument("--vectors-dir", default=os.path.join(HERE, "build", "vectors"))
    a = ap.parse_args()
    sys.path.insert(0, os.path.join(HERE, "tools"))
    import build  # noqa: E402
    bad = []
    if sorted(build.MUTANTS) != sorted(EXPECT):
        bad.append("mutant list differs from tools/build.py")
    for m in sorted(EXPECT):
        fn, want = EXPECT[m]
        p = subprocess.run([sys.executable] + (["-I"] if sys.flags.isolated else []) +
                           [os.path.join(HERE, "tools/run.py"), "--out", os.path.join(a.out, m),
                            "--vectors-dir", a.vectors_dir, "--mutant", m, "--only", fn],
                           capture_output=True, text=True, env=os.environ)
        text = p.stdout + p.stderr
        got = [ln for ln in text.splitlines() if ln.startswith("FAIL ")]
        missing = [w for w in want if not any(g.startswith(w) and fn in g for g in got)]
        other = [g for g in got if not any(g.startswith(w) for w in want + ["FAIL pinned_library_bytes"])]
        ok = p.returncode != 0 and "RESULT FAIL" in text and not missing and not other
        print(("PASS " if ok else "FAIL ") + "mutant_caught_" + m +
              (": " + " | ".join(g[:160] for g in got) if ok else
               ": rc=%d missing %s unexpected %s\n%s" % (p.returncode, missing, other, text[-1500:])))
        if not ok:
            bad.append(m)
    print("RESULT %s" % ("PASS" if not bad else "FAIL " + " ".join(bad)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
