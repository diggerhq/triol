"""Tirol A09 reference capture harness.

Runs authorized probe cases with explicit argv, explicit stdin bytes, a cleared
environment and a fresh case directory. Writes raw outputs and a versioned,
normalized record (v=0) per case, and compares records byte for byte.

Only a capture on Darwin arm64 is labeled native. Anything else is a host
self-test with native status "pending" and can never satisfy a native gate.
Standard library only.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import selectors
import shutil
import signal
import subprocess
import sys
import tempfile
import time

V = 0
HERE = Path(__file__).resolve().parent
PROBES = HERE / "probes"
CASES = HERE / "cases.json"
CFLAGS = ["-std=c11", "-D_POSIX_C_SOURCE=200809L", "-O1", "-Wall", "-Wextra", "-Werror"]
MAX_STREAM = 1 << 20
MAX_FILE = 1 << 20
PID_RE = re.compile(rb"\[pid (-?[0-9]+)\]")
NORMALIZATION = ["pid-marker-v0"]
OUTCOME_FIELDS = ("stdout_hex", "stderr_hex", "exit", "signal", "timed_out")


class HarnessError(Exception):
    pass


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def run_tool(argv):
    try:
        p = subprocess.run(argv, capture_output=True, timeout=30, env={"PATH": "/usr/bin:/bin"})
    except (OSError, subprocess.TimeoutExpired):
        return None
    text = (p.stdout or p.stderr).decode("utf-8", "replace").strip()
    return text if p.returncode == 0 else None


def host_info():
    """Describe the capture host. Values come from the host, never from arguments."""
    info = {
        "os": sys.platform,
        "arch": platform.machine(),
        "kernel": platform.release(),
        "kernel_version": platform.version(),
        "python": platform.python_version(),
    }
    if sys.platform == "darwin":
        info["product_version"] = run_tool(["/usr/bin/sw_vers", "-productVersion"])
        info["build_version"] = run_tool(["/usr/bin/sw_vers", "-buildVersion"])
        info["hw_model"] = run_tool(["/usr/sbin/sysctl", "-n", "hw.model"])
        info["cpu_brand"] = run_tool(["/usr/sbin/sysctl", "-n", "machdep.cpu.brand_string"])
        info["page_size"] = run_tool(["/usr/sbin/sysctl", "-n", "hw.pagesize"])
        info["translated"] = run_tool(["/usr/sbin/sysctl", "-n", "sysctl.proc_translated"])
    else:
        info["page_size"] = str(os.sysconf("SC_PAGE_SIZE"))
    return info


def native_status(info):
    """Native only for an untranslated Darwin arm64 host."""
    if info.get("os") == "darwin" and info.get("arch") == "arm64" and info.get("translated") in (None, "0"):
        return "native"
    return "pending"


def compiler_version(cc):
    return run_tool([cc, "--version"])


def build(out_dir, cc="cc"):
    """Build every probe. Returns {probe: {"path", "sha256", "source_sha256"}}."""
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    built = {}
    header = (PROBES / "common.h").read_bytes()
    for src in sorted(PROBES.glob("*.c")):
        exe = out_dir / src.stem
        cmd = [cc, *CFLAGS, "-o", str(exe), str(src)]
        p = subprocess.run(cmd, capture_output=True, env={"PATH": os.environ.get("PATH", "/usr/bin:/bin")})
        if p.returncode != 0:
            raise HarnessError(f"build failed for {src.name}: {p.stderr.decode(errors='replace')}")
        built[src.stem] = {
            "path": str(exe),
            "sha256": sha256(exe.read_bytes()),
            "source_sha256": sha256(src.read_bytes() + header),
            "build_argv": [Path(cc).name, *CFLAGS, "-o", src.stem, f"probes/{src.name}"],
        }
    return built


def load_cases(path=CASES):
    doc = json.loads(Path(path).read_text())
    if doc.get("v") != V:
        raise HarnessError("cases file version is not 0")
    seen = set()
    for c in doc["cases"]:
        for key in ("id", "probe", "argv", "stdin_hex", "env", "fixtures", "timeout_s"):
            if key not in c:
                raise HarnessError(f"case {c.get('id')} lacks {key}")
        if c["id"] in seen:
            raise HarnessError(f"duplicate case {c['id']}")
        seen.add(c["id"])
        if not c["argv"] or not all(isinstance(a, str) for a in c["argv"]):
            raise HarnessError(f"case {c['id']} needs explicit string argv")
        bytes.fromhex(c["stdin_hex"])
        for f in c["fixtures"]:
            safe_rel(f["path"])
            bytes.fromhex(f["hex"])
    return doc["cases"]


def safe_rel(rel):
    p = Path(rel)
    if p.is_absolute() or ".." in p.parts or not p.parts:
        raise HarnessError(f"unsafe fixture path {rel!r}")
    return p


def snapshot(root):
    """Map relative path to ("file", sha256, size) or ("dir",). Symlinks are recorded, not followed."""
    state = {}
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames.sort()
        for name in dirnames + sorted(filenames):
            full = Path(dirpath) / name
            rel = full.relative_to(root).as_posix()
            if full.is_symlink():
                state[rel] = ("symlink", sha256(os.readlink(full).encode()))
            elif full.is_dir():
                state[rel] = ("dir",)
            else:
                size = full.stat().st_size
                data = full.read_bytes()[:MAX_FILE] if size <= MAX_FILE else b""
                state[rel] = ("file", sha256(data) if size <= MAX_FILE else "oversize", size)
    return state


def file_effects(before, after):
    effects = []
    for rel in sorted(set(before) | set(after)):
        a, b = before.get(rel), after.get(rel)
        if a == b:
            continue
        if a is None:
            op = "created"
        elif b is None:
            op = "deleted"
        else:
            op = "modified"
        now = b or a
        e = {"path": rel, "op": op, "kind": now[0]}
        if b is not None and b[0] != "dir":
            e["sha256"] = b[1]
            if b[0] == "file":
                e["size"] = b[2]
        effects.append(e)
    return effects


def execute(exe, case, runner_pid=None):
    """Run one case in a fresh directory. Returns (outcome, raw, pid_info)."""
    work = Path(tempfile.mkdtemp(prefix="tirol-a09-"))
    try:
        case_dir = work / "case"
        case_dir.mkdir()
        for f in case["fixtures"]:
            dest = case_dir / safe_rel(f["path"])
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(bytes.fromhex(f["hex"]))
        before = snapshot(case_dir)
        stdin = bytes.fromhex(case["stdin_hex"])
        env = dict(case["env"])
        argv = list(case["argv"])
        streams = {"stdout": bytearray(), "stderr": bytearray()}
        timed_out = False
        with subprocess.Popen(argv, executable=str(exe), cwd=case_dir, env=env,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              bufsize=0, close_fds=True, start_new_session=True) as proc:
            child_pid = proc.pid
            try:
                proc.stdin.write(stdin)
            except BrokenPipeError:
                pass
            proc.stdin.close()
            deadline = time.monotonic() + float(case["timeout_s"])
            with selectors.DefaultSelector() as sel:
                sel.register(proc.stdout, selectors.EVENT_READ, "stdout")
                sel.register(proc.stderr, selectors.EVENT_READ, "stderr")
                while sel.get_map():
                    left = deadline - time.monotonic()
                    if left <= 0:
                        timed_out = True
                        break
                    for key, _ in sel.select(left):
                        data = os.read(key.fd, 65536)
                        if not data:
                            sel.unregister(key.fileobj)
                            continue
                        buf = streams[key.data]
                        if len(buf) + len(data) > MAX_STREAM:
                            raise HarnessError(f"{key.data} exceeded {MAX_STREAM} bytes")
                        buf.extend(data)
            if timed_out:
                try:
                    os.killpg(child_pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            rc = proc.wait(timeout=10)
        after = snapshot(case_dir)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    raw = {"stdout": bytes(streams["stdout"]), "stderr": bytes(streams["stderr"])}
    outcome = {
        "timed_out": timed_out,
        "exit": None if timed_out or rc < 0 else rc,
        "signal": None if timed_out or rc >= 0 else -rc,
        "file_effects": file_effects(before, after),
    }
    pids = {"self": child_pid, "runner": os.getpid() if runner_pid is None else runner_pid}
    return outcome, raw, pids


def normalize_pids(streams, pids):
    """Replace every "[pid N]" marker by its relationship to the case.

    SELF is the launched process, RUNNER its parent (this harness), P1, P2, ...
    are other PIDs in order of first appearance across stdout then stderr.
    Equal raw PIDs always map to equal labels and distinct ones to distinct labels.
    Returns (normalized streams, label map keyed by raw pid).
    """
    labels = {pids["self"]: "SELF", pids["runner"]: "RUNNER"}
    counter = [0]

    def label(m):
        n = int(m.group(1))
        if n not in labels:
            counter[0] += 1
            labels[n] = f"P{counter[0]}"
        return b"[pid " + labels[n].encode() + b"]"

    out = {name: PID_RE.sub(label, streams[name]) for name in ("stdout", "stderr")}
    return out, {str(k): v for k, v in labels.items()}


def make_record(case, probe, outcome, raw, pids, info, cc_version):
    norm, pid_map = normalize_pids(raw, pids)
    status = native_status(info)
    return {
        "v": V,
        "case_id": case["id"],
        "artifact": {"probe": case["probe"], "sha256": probe["sha256"],
                     "source_sha256": probe["source_sha256"], "build_argv": probe["build_argv"],
                     "provenance": "original Tirol A09 probe source, built on the capture host"},
        "input": {"argv": case["argv"], "stdin_hex": case["stdin_hex"], "env": case["env"],
                  "cwd": "$CASE_DIR", "fixtures": case["fixtures"], "timeout_s": case["timeout_s"]},
        "outcome": {
            "stdout_hex": norm["stdout"].hex(),
            "stderr_hex": norm["stderr"].hex(),
            "exit": outcome["exit"],
            "signal": outcome["signal"],
            "timed_out": outcome["timed_out"],
            "file_effects": outcome["file_effects"],
        },
        "normalization": {"rules": NORMALIZATION, "pid_labels": sorted(set(pid_map.values()))},
        "raw": {"stdout_sha256": sha256(raw["stdout"]), "stderr_sha256": sha256(raw["stderr"]),
                "stdout_bytes": len(raw["stdout"]), "stderr_bytes": len(raw["stderr"])},
        "capture": {"host": info, "native_status": status,
                    "kind": "native-reference" if status == "native" else "host-self-test",
                    "tools": {"cc": cc_version, "harness_v": V}},
    }


def validate(rec):
    """Reject malformed records and any native claim the host fields do not support."""
    errs = []
    if rec.get("v") != V:
        errs.append("v is not 0")
    for key in ("case_id", "artifact", "input", "outcome", "normalization", "raw", "capture"):
        if key not in rec:
            errs.append(f"missing {key}")
    if errs:
        return errs
    o = rec["outcome"]
    for f in OUTCOME_FIELDS + ("file_effects",):
        if f not in o:
            errs.append(f"outcome lacks {f}")
    for f in ("stdout_hex", "stderr_hex"):
        v = o.get(f, "")
        if not isinstance(v, str) or v != v.lower() or len(v) % 2:
            errs.append(f"{f} is not lower-case hex")
        else:
            try:
                bytes.fromhex(v)
            except ValueError:
                errs.append(f"{f} is not lower-case hex")
    if not o.get("timed_out") and (o.get("exit") is None) == (o.get("signal") is None):
        errs.append("exactly one of exit or signal is required")
    if not re.fullmatch(r"[0-9a-f]{64}", str(rec["artifact"].get("sha256", ""))):
        errs.append("artifact sha256 malformed")
    cap = rec["capture"]
    host = cap.get("host", {})
    if cap.get("native_status") not in ("native", "pending"):
        errs.append("native_status must be native or pending")
    if cap.get("native_status") == "native":
        if native_status(host) != "native":
            errs.append("native claimed without a Darwin arm64 host")
        for f in ("product_version", "build_version"):
            if not host.get(f):
                errs.append(f"native record lacks host {f}")
    if cap.get("native_status") == "native" and cap.get("kind") != "native-reference":
        errs.append("native record has wrong kind")
    return errs


def compare(expected, observed):
    """Return a list of divergences, first one first. Empty means identical."""
    div = []
    for side, rec in (("expected", expected), ("observed", observed)):
        for e in validate(rec):
            div.append(f"{side} invalid: {e}")
    if div:
        return div
    if expected["case_id"] != observed["case_id"]:
        div.append("case_id differs")
    if expected["artifact"]["sha256"] != observed["artifact"]["sha256"]:
        div.append("artifact sha256 differs (a rebuilt substitute is never compared)")
    if expected["input"] != observed["input"]:
        div.append("input differs")
    if expected["normalization"]["rules"] != observed["normalization"]["rules"]:
        div.append("normalization rules differ")
    eo, oo = expected["outcome"], observed["outcome"]
    for f in OUTCOME_FIELDS:
        if eo[f] != oo[f]:
            if f.endswith("_hex"):
                a, b = bytes.fromhex(eo[f]), bytes.fromhex(oo[f])
                at = next((i for i in range(min(len(a), len(b))) if a[i] != b[i]), min(len(a), len(b)))
                div.append(f"{f[:-4]} differs at byte {at} (expected {len(a)} bytes, observed {len(b)})")
            else:
                div.append(f"{f} differs: expected {eo[f]!r}, observed {oo[f]!r}")
    if eo["file_effects"] != oo["file_effects"]:
        div.append("file_effects differ")
    return div


def capture(cases, built, out_dir, cc="cc", repeat=2):
    """Run every case `repeat` times; keep the first run, report reruns that diverge as flaky."""
    out_dir = Path(out_dir)
    (out_dir / "raw").mkdir(parents=True, exist_ok=True)
    (out_dir / "records").mkdir(parents=True, exist_ok=True)
    info = host_info()
    ccv = compiler_version(cc)
    summary = {"v": V, "host": info, "native_status": native_status(info), "cc": ccv, "cases": {}}
    for case in cases:
        probe = built[case["probe"]]
        runs = []
        for i in range(repeat):
            outcome, raw, pids = execute(probe["path"], case)
            runs.append((make_record(case, probe, outcome, raw, pids, info, ccv), raw, pids))
        first, raw, pids = runs[0]
        flaky = [d for r, _, _ in runs[1:] for d in compare(first, r)]
        stem = case["id"]
        (out_dir / "raw" / f"{stem}.stdout").write_bytes(raw["stdout"])
        (out_dir / "raw" / f"{stem}.stderr").write_bytes(raw["stderr"])
        (out_dir / "raw" / f"{stem}.pids.json").write_text(json.dumps(pids, indent=1) + "\n")
        (out_dir / "records" / f"{stem}.json").write_text(json.dumps(first, indent=1, sort_keys=True) + "\n")
        summary["cases"][stem] = {"result": "flaky" if flaky else "captured", "divergence": flaky[:1],
                                  "record_sha256": sha256(json.dumps(first, sort_keys=True).encode())}
    (out_dir / "summary.json").write_text(json.dumps(summary, indent=1, sort_keys=True) + "\n")
    return summary


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("capture", help="build probes and capture every case")
    c.add_argument("--out", required=True)
    c.add_argument("--cc", default="cc")
    c.add_argument("--repeat", type=int, default=2)
    c.add_argument("--only", nargs="*")
    k = sub.add_parser("compare", help="compare expected and observed record files or directories")
    k.add_argument("expected")
    k.add_argument("observed")
    sub.add_parser("host", help="print the capture host description and native status")
    a = ap.parse_args(argv)
    if a.cmd == "host":
        info = host_info()
        print(json.dumps({"host": info, "native_status": native_status(info)}, indent=1))
        return 0
    if a.cmd == "capture":
        cases = [x for x in load_cases() if not a.only or x["id"] in a.only]
        out = Path(a.out)
        built = build(out / "bin", a.cc)
        s = capture(cases, built, out, a.cc, a.repeat)
        for cid, r in s["cases"].items():
            print(cid, r["result"], *r["divergence"])
        print("native_status", s["native_status"])
        return 1 if any(r["result"] != "captured" for r in s["cases"].values()) else 0
    exp, obs = Path(a.expected), Path(a.observed)
    pairs = ([(exp / p.name, p) for p in sorted(obs.glob("*.json"))] if obs.is_dir() else [(exp, obs)])
    if exp.is_dir():
        missing = {p.name for p in exp.glob("*.json")} - {p.name for p in obs.glob("*.json")}
    else:
        missing = set()
    bad = 0
    for e, o in pairs:
        if not e.exists():
            print(o.name, "fail", "no expected record")
            bad += 1
            continue
        d = compare(json.loads(e.read_text()), json.loads(o.read_text()))
        print(o.name, "fail" if d else "pass", *d[:1])
        bad += bool(d)
    for m in sorted(missing):
        print(m, "fail", "no observed record")
        bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
