#!/usr/bin/env python3
"""F08 check: build the Go subject, verify its pin, inspect it, plan it, run the oracle.

Usage: python3 -I tools/check.py --out DIR [--write] [--skip-build]

Exit 0 = every comparison matched the pinned vectors. --write regenerates
go/gofmt.pin.json's derived fields and go/gofmt.report.json (review the diff).
"""
import argparse
import hashlib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(HERE, "tools"))
import gofacts as ins  # noqa: E402

PIN = os.path.join(HERE, "go", "gofmt.pin.json")
REPORT = os.path.join(HERE, "go", "gofmt.report.json")
ROUTES = os.path.join(HERE, "go", "routes.json")
C04 = os.path.join(REPO, "runtime", "libsystem", "src", "libsystem.S")
CASES = os.path.join(HERE, "tests", "cases")


class Fail(Exception):
    pass


def sha(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def load(p):
    return json.load(open(p, encoding="utf-8"))


def dump(p, obj):
    with open(p, "w", encoding="utf-8") as f:
        json.dump(obj, f, indent=1, sort_keys=True)
        f.write("\n")


# ------------------------------------------------------------------ comparisons
# Each returns a list of problems; [] = match. tests/negatives.py feeds them mutants.

def cmp_pin(pin, subject_sha):
    want = pin["subject"]["sha256"]
    return [] if subject_sha == want else [f"BAD_HASH subject {subject_sha} want {want}"]


def cmp_report(report, pinned):
    probs = []
    if report["guest_libsystem"]["unrouted"]:
        probs.append(f"UNROUTED {report['guest_libsystem']['unrouted']}")
    tls = report["code"]["go_tls"]
    if not (tls.get("found") and tls.get("rt0_reads_tpidrro_masked_then_tlsinit")
            and tls.get("load_g_reads_tpidrro") and tls.get("scan_words") == [512]
            and len(tls.get("magic", [])) == 1):
        probs.append(f"TLS_EVIDENCE {json.dumps(tls, sort_keys=True)[:200]}")
    if report != pinned:
        keys = sorted(k for k in set(report) | set(pinned) if report.get(k) != pinned.get(k))
        sub = []
        for k in keys:
            a, b = report.get(k), pinned.get(k)
            if isinstance(a, dict) and isinstance(b, dict):
                sub += [f"{k}.{j}" for j in sorted(set(a) | set(b)) if a.get(j) != b.get(j)]
            else:
                sub.append(k)
        probs.append(f"DRIFT {sub}")
    return probs


def llvm_binds(path):
    """Independent reader: (segment, section-relative address, symbol) from llvm-objdump."""
    t = subprocess.run(["llvm-objdump", "--macho", "--bind", path], check=True,
                       capture_output=True, text=True).stdout
    out = set()
    for line in t.splitlines():
        f = line.split()
        if len(f) >= 7 and f[2].startswith("0x"):
            out.add((int(f[2], 16), f[6]))
    return out


def cmp_readers(report_binds, llvm):
    return [] if report_binds == llvm else [
        f"READERS_DISAGREE only-ours {sorted(report_binds - llvm)[:3]} only-llvm {sorted(llvm - report_binds)[:3]}"]


def cmp_plan(got, want, label):
    return [] if got == want else [f"PLAN_{label} got {got} want {want}"]


def cmp_run(got, want, label):
    return [] if got == want else [f"ORACLE_{label} got {json.dumps(got)} want {json.dumps(want)}"]


# ------------------------------------------------------------------ steps

def build(out):
    subprocess.run(["sh", os.path.join(HERE, "go", "build.sh"), out], check=True)


def tplan(out):
    tgt = os.path.join(out, "tgt")
    subprocess.run(["cargo", "build", "--quiet", "--release", "--locked", "--manifest-path",
                    os.path.join(REPO, "runtime", "plan", "Cargo.toml"), "--target-dir", tgt], check=True)
    return os.path.join(tgt, "release", "tplan")


def run_plan(tp, args):
    r = subprocess.run([tp] + args, capture_output=True, text=True)
    return {"exit": r.returncode, "stdout": json.loads(r.stdout) if r.stdout.strip() else None}


def run_case(binary, case):
    r = subprocess.run([binary] + case["argv"], cwd=CASES, capture_output=True,
                       stdin=subprocess.DEVNULL, timeout=60)
    return {"exit": r.returncode, "stdout": r.stdout.decode("utf-8", "replace"),
            "stderr": r.stderr.decode("utf-8", "replace")}


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--skip-build", action="store_true")
    a = ap.parse_args(argv[1:])
    out = os.path.abspath(a.out)
    if os.path.commonpath([out, REPO]) == REPO and not out.startswith(os.path.join(HERE, "build")):
        print("check: --out inside the repository must be runtime/languages/build", file=sys.stderr)
        return 64
    if not a.skip_build:
        build(out)
    subj = os.path.join(out, "gofmt.darwin-arm64")
    diag = os.path.join(out, "gofmt-nodwarf.darwin-arm64")
    host = os.path.join(out, "gofmt.host")
    pin = load(PIN)
    probs = []

    goversion = open(os.path.join(out, "goversion")).read().strip()
    if goversion != pin["toolchain"]["version"]:
        probs.append(f"TOOLCHAIN {goversion}")
    s_sha, d_sha = sha(subj), sha(diag)
    print(f"subject gofmt.darwin-arm64 sha256 {s_sha}")
    print(f"diag    gofmt-nodwarf      sha256 {d_sha}")

    report = ins.report(subj, load(ROUTES), ins.c04_exports(C04))
    tp = tplan(out)
    plan = {
        "subject_survey": run_plan(tp, ["--survey", subj]),
        "subject_link": run_plan(tp, ["--main", "/usr/bin/gofmt", "--image", f"/usr/bin/gofmt={subj}"]),
        "diag_survey": run_plan(tp, ["--survey", diag]),
    }
    cases = load(os.path.join(CASES, "cases.json"))
    oracle = {c["id"]: run_case(host, c) for c in cases["cases"]}

    if a.write:
        pin["subject"] = {"sha256": s_sha, "size": os.path.getsize(subj)}
        pin["diagnostic"] = {"sha256": d_sha, "size": os.path.getsize(diag)}
        pin["plan"] = plan
        for c in cases["cases"]:
            c["expect"] = oracle[c["id"]]
        dump(PIN, pin)
        dump(REPORT, report)
        dump(os.path.join(CASES, "cases.json"), cases)
        print("wrote pins; review the diff")
        return 0

    probs += cmp_pin(pin, s_sha)
    if d_sha != pin["diagnostic"]["sha256"]:
        probs.append(f"BAD_HASH diagnostic {d_sha}")
    probs += cmp_report(report, load(REPORT))
    mo = ins.read_macho(open(subj, "rb").read())
    segs = {g["name"]: int(g["vmaddr"], 16) for g in mo["segments"]}
    ours = {(segs[b["segment"]] + int(b["offset"], 16), b["symbol"]) for b in mo["binds"]}
    probs += cmp_readers(ours, llvm_binds(subj))
    print(f"readers: {len(ours)} bind sites, llvm-objdump agrees: {not cmp_readers(ours, llvm_binds(subj))}")
    for k, v in plan.items():
        probs += cmp_plan(v, pin["plan"][k], k)
    # Since F08-1 the planner accepts the file-only __DWARF segment as never mapped, so the
    # DWARF-stripped diagnostic build must survey exactly like the subject. A planner that
    # still reacts to __DWARF (or to the flat namespace only in one build) fails here.
    if plan["diag_survey"] != plan["subject_survey"]:
        probs.append("PLAN_DWARF_MATTERS")
    for c in cases["cases"]:
        probs += cmp_run(oracle[c["id"]], c["expect"], c["id"])

    g = report["guest_libsystem"]
    print(f"namespace {report['namespace']}, {report['bind_count']} binds, {report['macho']['rebases']} rebases, "
          f"{len(report['imports'])} imports: {len(g['provided'])} in C04, "
          f"{sum(len(v) for v in g['missing_by_requirement'].values())} routed to "
          f"{len(g['missing_by_requirement'])} requirements, {len(g['unrouted'])} unrouted")
    print(f"go TLS: TPIDRRO_EL0&~7 word array, key via pthread_key_create, magic "
          f"{report['code']['go_tls'].get('magic')}, scan {report['code']['go_tls'].get('scan_words')} words")
    for k, v in plan.items():
        print(f"tplan {k}: exit {v['exit']} {json.dumps(v['stdout'], sort_keys=True)}")
    for c in cases["cases"]:
        o = oracle[c["id"]]
        print(f"oracle {c['id']}: exit {o['exit']} stdout {len(o['stdout'])}B stderr {o['stderr']!r}")
    if probs:
        for p in probs:
            print("FAIL", p)
        return 1
    print("CHECK PASS: F08 (discovery; guest and Mac columns not run, see README)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
