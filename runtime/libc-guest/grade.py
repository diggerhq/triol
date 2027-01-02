"""Boot each case in isolation. Never promote a shared startup failure to row evidence."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys

out = Path("images")
native = Path("fixtures/native")
kernel = "target/aarch64-unknown-none-softfloat/debug/tirol-dynamic"
marker = b"L05-6 main\n"


def boot(name, index):
    seed = out/"input"
    seed.write_bytes(index.to_bytes(2, "big")+os.urandom(14))
    cmd = ["qemu-system-aarch64", "-machine", "virt-8.2,gic-version=3,virtualization=off,secure=off",
           "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M", "-display", "none",
           "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", kernel,
           "-device", f"loader,file={seed},addr=0x41000000,force-raw=on"]
    p = sp.run(cmd, capture_output=True, timeout=30, check=True)
    (out/f"{name}-{index}.log").write_bytes(p.stdout)
    return parse(p.stdout.decode("ascii").splitlines())


def parse(lines):
    lines = lines[lines.index("T0 BOOT 14"):]
    assert lines[:2] == ["T0 BOOT 14", "T0 START 1"] and lines[-2:] == ["T0 CLEAN 0 0", "T0 END"], lines
    streams = {1: b"", 2: b""}
    unsupported = []
    for line in lines[2:-3]:
        if line.startswith("T0 UNSUPPORTED 1 "):
            unsupported.append(line)
        else:
            m = re.fullmatch(r"T0 DATA 1 ([12]) ([a-f0-9]+)", line)
            assert m, line
            streams[int(m[1])] += bytes.fromhex(m[2])
    assert re.fullmatch(r"T0 (EXIT|SIGNAL|FAULT) 1 \S+", lines[-3]), lines
    return (streams[2].startswith(marker), streams[1], streams[2].removeprefix(marker),
            lines[-3], unsupported)


def cases(name):
    if name == "probe":
        for c in json.loads((native/"cases.json").read_text())["cases"]:
            ref = json.loads((native/"expected"/(c["id"]+".json")).read_text())
            yield c["id"], "C01", ref["outcome"]
    elif name == "strings":
        host = json.loads(Path("runtime/libc-strings/evidence/report-glibc.json").read_text())
        for r in host["rows"]:
            yield r["id"], r["tag"], r["status"]
    else:
        for line in Path("runtime/libc-stdio/evidence/trixie/glibc.jsonl").read_text().splitlines():
            r = json.loads(line)
            if "id" in r:
                yield r["id"], r["tag"], r["status"]


def compare(name, key, ref, stdout, stderr, terminal):
    if name == "probe":
        expected = (f"T0 SIGNAL 1 {ref['signal']}" if ref["signal"] else f"T0 EXIT 1 {ref['exit']}")
        return (terminal, stdout.hex(), stderr.hex()) == (expected, ref["stdout_hex"], ref["stderr_hex"])
    if stderr:
        return False
    if name == "strings":
        return terminal == "T0 EXIT 1 0" and stdout.split()[:2] == [b"PASS", key.encode()]
    head, row, summary = map(json.loads, stdout.splitlines())
    assert row["id"] == key and head["label"] == "L05"
    if name == "mutant":
        return (key == "pf.trunc" and terminal == "T0 EXIT 1 1" and row["status"] == "fail"
                and row["got"] == "3:123" and row["expect"] == "5:123")
    return terminal == "T0 EXIT 1 0" and row["status"] == "pass" and summary["summary"]["pass"] == 1


def run(name):
    image = out/name
    sp.run([sys.executable, "-I", "runtime/libc-guest/launch.py", image], check=True)
    rows = list(cases(name))
    if name in ("mutant", "diagnostic"):
        rows = rows[:1]
    assert len(rows) == {"stdio":111, "strings":211, "probe":20, "mutant":1, "diagnostic":1}[name]
    if name in ("stdio", "strings", "probe"):
        assert [r[0] for r in rows] == json.loads((out/(name+".cases")).read_text())
    report = []
    blocked = None
    for i, (key, tag, ref) in enumerate(rows):
        item = dict(id=key, tag=tag, host=ref)
        report.append(item)
        if blocked:
            item.update(status="blocked", cause=blocked)
            continue
        started, stdout, stderr, terminal, unsupported = boot(name, i)
        item.update(terminal=terminal, unsupported=unsupported)
        if unsupported or not started or name == "diagnostic" or terminal.startswith("T0 FAULT"):
            item["status"] = "unsupported" if unsupported else "failed"
            if not started:
                blocked = (unsupported or [terminal])[0]
        else:
            ok = compare(name, key, ref, stdout, stderr, terminal)
            item["status"] = "pass" if ok else "failed"
            if not ok:
                item.update(stdout_hex=stdout.hex(), stderr_hex=stderr.hex())
            if name in ("strings", "stdio"):
                item["matches_host"] = item["status"] == ref.lower()
    result = dict(v=0, image=hashlib.sha256(image.read_bytes()).hexdigest(), rows=report)
    (out/(name+".report.json")).write_text(json.dumps(result, indent=2))
    print(name, len(report), "first divergence", next(({k:v for k,v in r.items() if k != "host"}
          for r in report if r["status"] != "pass"), None),
          flush=True)
    return all(r["status"] == "pass" for r in report)


if __name__ == "__main__":
    results = [run(n) for n in ["stdio", "strings", "probe", "mutant", "diagnostic"]]
    sys.exit(0 if all(results[:4]) else 1)
