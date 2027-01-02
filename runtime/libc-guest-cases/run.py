"""Grade fresh single-case boots. Keep raw controls separate from libc results."""
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, "runtime/libc-guest")
import grade

out = grade.out
sizes = {"stdio": 111, "strings": 211, "probe": 20}
statuses = ("pass", "fail", "unsupported", "blocked", "flaky")


def classify(name, key, tag, ref, boot):
    started, stdout, stderr, end, unsupported = boot
    if unsupported:
        return "unsupported"
    if not started:
        return "blocked"
    if name == "probe":
        return "pass" if grade.compare(name, key, ref, stdout, stderr, end) else "fail"
    if stderr or end != "T0 EXIT 1 0":
        return "fail"
    if name == "strings":
        lines = stdout.splitlines()
        if len(lines) != 2:
            return "fail"
        for state, status, counts in [
            (b"PASS", "pass", b"pass=1 fail=0 unavailable=0"),
            (b"UNAVAILABLE", "unsupported", b"pass=0 fail=0 unavailable=1"),
        ]:
            if (lines[0].split()[:3] == [state, key.encode(), tag.encode()]
                    and lines[1] == b"L05-4 unnamed: " + counts):
                return status
        return "fail"
    try:
        head, row, summary = map(json.loads, stdout.splitlines())
        if (head["label"], row["id"], row["tag"]) != ("L05", key, tag):
            return "fail"
        for state, status in [("pass", "pass"), ("skip", "unsupported")]:
            counts = {"pass": 0, "fail": 0, "error": 0, "skip": 0}
            counts[state] = 1
            if row["status"] == state and summary == {"summary": counts}:
                return status
    except (ValueError, KeyError, TypeError):
        pass
    return "fail"


def control(name, key, boot):
    started, stdout, stderr, end, unsupported = boot
    if not started or unsupported:
        return False
    if name == "missing":
        return (key == "normal-open-fixture" and end == "T0 EXIT 1 2" and not stdout
                and stderr == b"open data.bin: errno 2: No such file or directory\n")
    try:
        head, row, summary = map(json.loads, stdout.splitlines())
        return (head["label"] == "L05" and row["id"] == key and row["tag"] == "iso"
                and summary == {"summary": {"pass": 0, "fail": 1, "skip": 0, "error": 0}}
                and grade.compare("mutant", key, None, stdout, stderr, end))
    except (ValueError, KeyError, TypeError, AssertionError):
        return False


def launch(name):
    image = out/("probe" if name == "missing" else name)
    subprocess.run([sys.executable, "-I", "launch_case.py", image], check=True,
                   env=dict(os.environ, OMIT_FILE="1" if name == "missing" else ""))


def measure(name, i, row):
    boots = [grade.boot(name+"-a", i)]
    if boots[0][0]:
        boots.append(grade.boot(name+"-b", i))
    started, stdout, stderr, end, unsupported = boots[0]
    if boots[0] != boots[-1]:
        status = "flaky"
    elif name in sizes:
        status = classify(name, *row, boots[0])
    else:
        status = "pass" if control(name, row[0], boots[0]) else "fail"
    result = dict(status=status, main=started, terminal=end, unsupported=unsupported)
    if status != "pass" or name not in sizes:
        result.update(stdout_hex=stdout.hex(), stderr_hex=stderr.hex())
    return result


def run():
    report = dict(v=0, suites={}, controls={})
    stop = None
    for name, size in sizes.items():
        cases = list(grade.cases(name))
        ids = json.loads((out/(name+".cases")).read_text())
        assert len(cases) == len(set(ids)) == size and [c[0] for c in cases] == ids
        if not stop:
            launch(name)
        rows = []
        for i, case in enumerate(cases):
            key, tag, ref = case
            if stop:
                result = dict(status="blocked", cause=stop)
            else:
                result = measure(name, i, case)
                if not result["main"]:
                    stop = f"{name}/{key}: {result['unsupported'] or result['terminal']}"
                    print("startup stopped", stop, flush=True)
            rows.append(dict(id=key, tag=tag, reference=ref, **result))
        totals = Counter(r["status"] for r in rows)
        counts = {s: totals[s] for s in statuses}
        print(name, counts, flush=True)
        report["suites"][name] = dict(rows=rows, counts=counts,
            sha256=hashlib.sha256((out/name).read_bytes()).hexdigest())
    for name, suite, key in [("mutant", "stdio", "pf.trunc"),
                             ("missing", "probe", "normal-open-fixture")]:
        i, case = next((i, c) for i, c in enumerate(grade.cases(suite)) if c[0] == key)
        if stop:
            result = dict(status="blocked", cause=stop)
        else:
            launch(name)
            result = measure(name, i, case)
        report["controls"][name] = dict(id=key, **result)
        print(name, result["status"])
    (out/"report.json").write_text(json.dumps(report, indent=2)+"\n")
    return (all(s["counts"]["pass"] == len(s["rows"]) for s in report["suites"].values())
            and all(r["status"] == "pass" for r in report["controls"].values()))


if __name__ == "__main__":
    sys.exit(0 if run() else 1)
