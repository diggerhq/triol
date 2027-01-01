#!/usr/bin/env python3
"""D02: run a frozen D01 corpus on an alternative runtime and compare with the native Mac records.

  python3 -m research.comparison.tools.altrun run --system NAME --cases CASES.json \
      --expected EXPECTED_DIR --exe BIN --out DIR [--repeat 5] [--prefix ARG ...] [--control]
  python3 -m research.comparison.tools.altrun measure-self   # cost of the measuring wrapper alone

Each case runs through the A09 harness (`qa.reference.harness.execute`: exact argv, empty env,
fresh cwd, stdin bytes, timeout). The executable A09 launches is a generated wrapper that runs
`PREFIX... BIN ARGS...` (or execs BIN directly with argv[0] kept when there is no prefix), waits
with wait4 and writes wall time and rusage to a side file, so nothing is added to the guest's
stdout or stderr. A signal death is re-raised, so the outcome keeps signal versus exit.

Without --control the binary must have the case file's pinned SHA-256 (identical hash rule) and
records are compared byte-exact with the expected (native) records using A09's comparison. With
--control a different artifact (e.g. jq built for Linux) runs the same cases; its records are
compared on outcome only and labelled as a control, never as a D02 result for the pinned binary.

Sample definitions: `cold` is the first run of a case in this process (no earlier run of that
case, but possibly earlier runs of other cases: see `first_in_sandbox`); `warm` is every later run.
Standard library only.
"""
import argparse
import hashlib
import json
import os
import sys
import tempfile
import time
from pathlib import Path

from qa.reference import harness as A09

try:  # D01, once merged
    from qa.external import runner as _D01
    D01_SOURCE = "qa.external.runner"
except ImportError:  # speculative start: stub listed in the PR body
    _D01 = None
    D01_SOURCE = "research/comparison/stubs/d01_record.py"
from research.comparison.stubs import d01_record as STUB

V = 0


class AltError(Exception):
    pass


def sha256_file(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def load_cases(path):
    doc = json.loads(Path(path).read_text())
    if _D01 is not None:
        return _D01.load_cases(path)
    return STUB.load_cases_doc(doc)


def make_record(doc, case, exe_sha, outcome, raw, pids, info):
    if _D01 is not None:
        return _D01.make_record(doc, case, exe_sha, outcome, raw, pids, info, None)
    return STUB.make_record(A09, doc, case, exe_sha, outcome, raw, pids, info, None)


WRAPPER = r'''#!{python} -I
import json, os, resource, signal, sys, time
cfg = json.load(open({cfg!r}))
args = sys.argv[1:]
if cfg["prefix"]:
    path, argv = cfg["prefix"][0], cfg["prefix"] + [cfg["exe"]] + args
else:
    path, argv = cfg["exe"], [cfg["argv0"]] + args
t0 = time.monotonic()
pid = os.fork()
if pid == 0:
    try:
        os.execv(path, argv)
    finally:
        os._exit(127)
for s in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
    signal.signal(s, lambda n, f: os.kill(pid, n))
while True:
    try:
        _, status, ru = os.wait4(pid, 0)
        break
    except InterruptedError:
        continue
wall = time.monotonic() - t0
rss = ru.ru_maxrss // 1024 if sys.platform == "darwin" else ru.ru_maxrss  # darwin reports bytes
with open(cfg["stats"], "w") as f:
    json.dump({{"wall_s": round(wall, 6), "maxrss_kib": rss, "utime_s": round(ru.ru_utime, 6),
               "stime_s": round(ru.ru_stime, 6), "status": status}}, f)
if os.WIFSIGNALED(status):
    sig = os.WTERMSIG(status)
    if sig not in (signal.SIGKILL, signal.SIGSTOP):
        signal.signal(sig, signal.SIG_DFL)
    os.kill(os.getpid(), sig)
sys.exit(os.WEXITSTATUS(status))
'''


def make_wrapper(tmp, exe, prefix):
    tmp = Path(tmp)
    cfg = tmp / "wrap.json"
    stats = tmp / "stats.json"
    cfg.write_text(json.dumps({"exe": str(Path(exe).resolve()), "prefix": list(prefix),
                               "argv0": "jq", "stats": str(stats)}))
    w = tmp / "wrap.py"
    w.write_text(WRAPPER.format(python=sys.executable, cfg=str(cfg)))
    w.chmod(0o755)
    return w, stats


def run_case(wrapper, stats, case):
    if stats.exists():
        stats.unlink()
    t0 = time.monotonic()
    outcome, raw, pids = A09.execute(wrapper, case)
    outer = time.monotonic() - t0
    sample = json.loads(stats.read_text()) if stats.exists() else {"wall_s": None, "maxrss_kib": None}
    sample.pop("status", None)
    sample["harness_wall_s"] = round(outer, 6)
    return outcome, raw, pids, sample


def run(system, cases_path, expected_dir, exe, out_dir, repeat=5, prefix=(), control=False, only=None):
    if repeat < 2:
        raise AltError("repeat must be at least 2 (one cold and one warm sample)")
    doc = load_cases(cases_path)
    exe_sha = sha256_file(exe)
    pinned = doc["artifact"]["sha256"]
    if not control and exe_sha != pinned:
        raise AltError(f"binary sha256 {exe_sha} is not the pinned {pinned}; use --control for another artifact")
    if control and exe_sha == pinned:
        raise AltError("--control needs a different artifact than the pinned one")
    out = Path(out_dir)
    (out / "records").mkdir(parents=True, exist_ok=True)
    (out / "raw").mkdir(parents=True, exist_ok=True)
    info = A09.host_info()
    summary = {"v": V, "ticket": "D02", "system": system, "corpus": doc["corpus"], "cases_sha256": sha256_file(cases_path),
               "artifact_sha256": exe_sha, "pinned_sha256": pinned, "control": control, "prefix": list(prefix),
               "host": info, "repeat": repeat, "d01_record_source": D01_SOURCE,
               "definitions": {"cold": "run 0 of a case in this process", "warm": "runs 1.. of the same case",
                               "wall_s": "fork to wait4 of the runtime process, inside the wrapper",
                               "harness_wall_s": "A09 execute end to end, including wrapper start"},
               "cases": {}}
    first = True
    with tempfile.TemporaryDirectory(prefix="tirol-d02-") as tmp:
        wrapper, stats = make_wrapper(tmp, exe, prefix)
        for case in doc["cases"]:
            if only and case["id"] not in only:
                continue
            recs, samples = [], []
            for i in range(repeat):
                outcome, raw, pids, sample = run_case(wrapper, stats, case)
                sample["first_in_sandbox"] = first
                first = False
                recs.append((make_record(doc, case, exe_sha, outcome, raw, pids, info), raw))
                samples.append(sample)
            rec, raw = recs[0]
            cid = case["id"]
            (out / "raw" / f"{cid}.stdout").write_bytes(raw["stdout"])
            (out / "raw" / f"{cid}.stderr").write_bytes(raw["stderr"])
            (out / "records" / f"{cid}.json").write_text(json.dumps(rec, indent=1, sort_keys=True) + "\n")
            flaky = [d for r, _ in recs[1:] for d in A09.compare(rec, r)]
            exp_path = Path(expected_dir) / f"{cid}.json"
            if not exp_path.exists():
                div = ["no expected record"]
            else:
                exp = json.loads(exp_path.read_text())
                div = compare_record(exp, rec, control)
            status = "flaky" if flaky else ("pass" if not div else "fail")
            summary["cases"][cid] = {
                "status": status, "expect": case["expect"], "exit": rec["outcome"]["exit"],
                "signal": rec["outcome"]["signal"], "timed_out": rec["outcome"]["timed_out"],
                "first_divergence": (flaky or div)[:1], "divergences": len(flaky or div),
                "cold": samples[0], "warm": samples[1:]}
    n = {k: sum(c["status"] == k for c in summary["cases"].values()) for k in ("pass", "fail", "flaky")}
    summary["counts"] = n
    (out / "summary.json").write_text(json.dumps(summary, indent=1, sort_keys=True) + "\n")
    return summary


def compare_record(expected, observed, control=False):
    """A09 comparison; a control may differ only in the artifact hash."""
    div = A09.compare(expected, observed)
    if control:
        div = [d for d in div if not d.startswith("artifact sha256 differs")]
    if expected.get("expect") != observed.get("expect") or expected.get("class") != observed.get("class"):
        div.append("case expectation differs")
    return div


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--system", required=True)
    r.add_argument("--cases", required=True)
    r.add_argument("--expected", required=True)
    r.add_argument("--exe", required=True)
    r.add_argument("--out", required=True)
    r.add_argument("--repeat", type=int, default=5)
    r.add_argument("--prefix", action="append", default=[])
    r.add_argument("--control", action="store_true")
    r.add_argument("--only", action="append")
    sub.add_parser("measure-self")
    a = ap.parse_args(argv)
    if a.cmd == "measure-self":
        with tempfile.TemporaryDirectory() as tmp:
            w, stats = make_wrapper(tmp, "/bin/true", [])
            case = {"id": "self", "argv": ["true"], "stdin_hex": "", "env": {}, "fixtures": [], "timeout_s": 10}
            print(json.dumps([run_case(w, stats, case)[3] for _ in range(5)]))
        return 0
    s = run(a.system, a.cases, a.expected, a.exe, a.out, a.repeat, a.prefix, a.control, a.only)
    for cid, c in s["cases"].items():
        print(cid, c["status"], "exit", c["exit"], "cold", c["cold"]["wall_s"],
              "warm", [w["wall_s"] for w in c["warm"]], *c["first_divergence"])
    print("counts", json.dumps(s["counts"]))
    return 1 if s["counts"]["fail"] or s["counts"]["flaky"] else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (AltError, STUB.EvalError) as e:
        print(f"error: {e}", file=sys.stderr)
        sys.exit(2)
