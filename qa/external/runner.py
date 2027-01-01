"""Tirol D01 third-party evaluation runner.

Runs an unmodified vendor CLI through the A09 reference harness (qa.reference.harness:
execute, make_record, validate, compare) so every record carries the same host
description and native status rules as A09. Only the artifact block differs: it names
the vendor binary and its pinned SHA-256 instead of an A09 probe.

  python3 -m qa.external.runner host
  python3 -m qa.external.runner capture --exe BIN --cases CASES.json --out DIR [--repeat 3]
  python3 -m qa.external.runner compare EXPECTED_DIR OBSERVED_DIR --cases CASES.json
  python3 -m qa.external.runner digest DIR

`capture` refuses a binary whose SHA-256 is not the one pinned in the case file, runs
every case `repeat` times and exits 1 if any case is flaky or its outcome class
(valid: exit 0; invalid: nonzero exit or signal) is not the declared one.
`compare` allows only the differences the case file predeclares; none are predeclared
in v0 beyond the A09 pid-marker-v0 normalization.
Standard library only; runs on Python 3.9 (the reference Mac's /usr/bin/python3).
"""
import argparse
import hashlib
import json
import sys
from pathlib import Path

from qa.reference import harness as A09

V = 0
HERE = Path(__file__).resolve().parent
ALLOWED_DIFFERENCES = set()  # v0: nothing beyond A09 normalization may differ


class EvalError(Exception):
    pass


def sha256_file(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def load_cases(path):
    doc = json.loads(Path(path).read_text())
    if doc.get("v") != V:
        raise EvalError("case file version is not 0")
    for key in ("corpus", "artifact", "allowed_differences", "cases"):
        if key not in doc:
            raise EvalError(f"case file lacks {key}")
    if not A09.re.fullmatch(r"[0-9a-f]{64}", doc["artifact"].get("sha256", "")):
        raise EvalError("artifact sha256 malformed")
    unknown = set(doc["allowed_differences"]) - ALLOWED_DIFFERENCES
    if unknown:
        raise EvalError(f"undeclared difference classes {sorted(unknown)}")
    seen = set()
    for c in doc["cases"]:
        for key in ("id", "expect", "argv", "stdin_hex", "env", "fixtures", "timeout_s", "class"):
            if key not in c:
                raise EvalError(f"case {c.get('id')} lacks {key}")
        if c["expect"] not in ("valid", "invalid"):
            raise EvalError(f"case {c['id']} expect must be valid or invalid")
        if c["id"] in seen:
            raise EvalError(f"duplicate case {c['id']}")
        seen.add(c["id"])
        if not c["argv"] or not all(isinstance(a, str) for a in c["argv"]):
            raise EvalError(f"case {c['id']} needs explicit string argv")
        bytes.fromhex(c["stdin_hex"])
        for f in c["fixtures"]:
            A09.safe_rel(f["path"])
            bytes.fromhex(f["hex"])
    n = {k: sum(c["expect"] == k for c in doc["cases"]) for k in ("valid", "invalid")}
    if n["valid"] < 5 or n["invalid"] < 5:
        raise EvalError(f"need at least five valid and five invalid cases, have {n}")
    return doc


def outcome_class(rec):
    o = rec["outcome"]
    if o["timed_out"]:
        return "timed_out"
    return "valid" if o["exit"] == 0 else "invalid"


def make_record(doc, case, exe_sha, outcome, raw, pids, info, ccv):
    probe = {"sha256": exe_sha, "source_sha256": doc["artifact"]["sha256"], "build_argv": []}
    rec = A09.make_record(dict(case, probe=doc["artifact"]["name"]), probe, outcome, raw, pids, info, ccv)
    rec["artifact"] = {"name": doc["artifact"]["name"], "sha256": exe_sha,
                       "provenance": doc["artifact"]["provenance"], "corpus": doc["corpus"]}
    rec["expect"] = case["expect"]
    rec["class"] = case["class"]
    return rec


def capture(doc, exe, out_dir, repeat=3):
    exe_sha = sha256_file(exe)
    if exe_sha != doc["artifact"]["sha256"]:
        raise EvalError(f"binary sha256 {exe_sha} is not the pinned {doc['artifact']['sha256']}")
    out_dir = Path(out_dir)
    (out_dir / "records").mkdir(parents=True, exist_ok=True)
    (out_dir / "raw").mkdir(parents=True, exist_ok=True)
    info = A09.host_info()
    ccv = None  # nothing is compiled: the vendor binary runs as downloaded
    summary = {"v": V, "corpus": doc["corpus"], "artifact_sha256": exe_sha, "host": info,
               "native_status": A09.native_status(info), "repeat": repeat, "cases": {}}
    for case in doc["cases"]:
        runs = []
        for _ in range(repeat):
            outcome, raw, pids = A09.execute(exe, case)
            runs.append((make_record(doc, case, exe_sha, outcome, raw, pids, info, ccv), raw, pids))
        first, raw, pids = runs[0]
        errs = A09.validate(first)
        flaky = [d for r, _, _ in runs[1:] for d in A09.compare(first, r)]
        got = outcome_class(first)
        result = "captured"
        if errs:
            result = "invalid-record"
        elif flaky:
            result = "flaky"
        elif got != case["expect"]:
            result = "class-mismatch"
        cid = case["id"]
        (out_dir / "raw" / f"{cid}.stdout").write_bytes(raw["stdout"])
        (out_dir / "raw" / f"{cid}.stderr").write_bytes(raw["stderr"])
        (out_dir / "records" / f"{cid}.json").write_text(json.dumps(first, indent=1, sort_keys=True) + "\n")
        summary["cases"][cid] = {"result": result, "expect": case["expect"], "observed_class": got,
                                 "exit": first["outcome"]["exit"], "signal": first["outcome"]["signal"],
                                 "divergence": (errs or flaky)[:1],
                                 "record_sha256": A09.sha256(json.dumps(first, sort_keys=True).encode())}
    (out_dir / "summary.json").write_text(json.dumps(summary, indent=1, sort_keys=True) + "\n")
    return summary


def compare_dirs(doc, expected, observed):
    """Return {case_id: [divergences]} for every case in the case file."""
    allowed = set(doc["allowed_differences"])
    out = {}
    for case in doc["cases"]:
        e, o = Path(expected) / f"{case['id']}.json", Path(observed) / f"{case['id']}.json"
        if not e.exists():
            out[case["id"]] = ["no expected record"]
            continue
        if not o.exists():
            out[case["id"]] = ["no observed record"]
            continue
        er, orec = json.loads(e.read_text()), json.loads(o.read_text())
        div = [d for d in A09.compare(er, orec) if d.split(" ")[0] not in allowed]
        if er.get("expect") != orec.get("expect") or er.get("class") != orec.get("class"):
            div.append("case expectation differs")
        out[case["id"]] = div
    extra = {p.stem for p in Path(observed).glob("*.json")} - {c["id"] for c in doc["cases"]}
    for x in sorted(extra):
        out[x] = ["observed record not in case file"]
    return out


def digest(path):
    """SHA-256 over sorted (relative path, file sha256) lines: names a result set without revealing it."""
    root = Path(path)
    lines = [f"{p.relative_to(root).as_posix()} {sha256_file(p)}\n" for p in sorted(root.rglob("*")) if p.is_file()]
    return A09.sha256("".join(lines).encode()), len(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("host")
    c = sub.add_parser("capture")
    c.add_argument("--exe", required=True)
    c.add_argument("--cases", required=True)
    c.add_argument("--out", required=True)
    c.add_argument("--repeat", type=int, default=3)
    k = sub.add_parser("compare")
    k.add_argument("expected")
    k.add_argument("observed")
    k.add_argument("--cases", required=True)
    d = sub.add_parser("digest")
    d.add_argument("dir")
    a = ap.parse_args(argv)
    if a.cmd == "host":
        info = A09.host_info()
        print(json.dumps({"host": info, "native_status": A09.native_status(info)}, indent=1))
        return 0
    if a.cmd == "digest":
        h, n = digest(a.dir)
        print(h, n)
        return 0
    doc = load_cases(a.cases)
    if a.cmd == "capture":
        s = capture(doc, a.exe, a.out, a.repeat)
        for cid, r in s["cases"].items():
            print(cid, r["result"], r["expect"], "exit", r["exit"], "signal", r["signal"], *r["divergence"])
        print("native_status", s["native_status"])
        return 1 if any(r["result"] != "captured" for r in s["cases"].values()) else 0
    res = compare_dirs(doc, a.expected, a.observed)
    for cid, div in res.items():
        print(cid, "fail" if div else "pass", *div[:1])
    return 1 if any(res.values()) else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except EvalError as e:
        print(f"error: {e}", file=sys.stderr)
        sys.exit(2)
