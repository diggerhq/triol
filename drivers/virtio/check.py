#!/usr/bin/env python3
"""F09 QEMU scenarios. Usage: check.py <guest-elf> --out <dir>

Every verdict comes from the host side: the scratch image is parsed by tools/twv.py (not by
the guest), outputs are compared with bytes computed here, and image digests are taken
before and after each run. Guest serial lines are only cross-checked.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "tools"))
import twv  # noqa: E402

QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2")
FORBIDDEN = re.compile(r"virtfs|fsdev|(?<![A-Za-z0-9])9p(?![A-Za-z0-9])|vhost-user|virtiofs|netdev|-net\b|hostfwd|smb=|vvfat|fat:")


class Fail(Exception):
    pass


def need(cond, msg):
    if not cond:
        raise Fail(msg)


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def qemu_argv(elf, drives, modern=True):
    """drives: list of (path, readonly). Raw images only: no host directory is ever exposed."""
    a = [QEMU, "-machine", f"{MACHINE},gic-version=3,virtualization=off,secure=off",
         "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "256M", "-display", "none",
         "-nodefaults", "-nic", "none", "-no-reboot", "-serial", "stdio", "-monitor", "none"]
    if modern:
        a += ["-global", "virtio-mmio.force-legacy=false"]
    for i, (path, ro) in enumerate(drives):
        a += ["-drive", f"if=none,id=d{i},format=raw,file={path}" + (",readonly=on" if ro else ""),
              "-device", f"virtio-blk-device,drive=d{i}"]
    a += ["-kernel", elf]
    # Paths are random temp names (e.g. f09-xx829p); scan only option tokens, not file= values.
    joined = " ".join(re.sub(r"file=[^,]*", "file=IMG", x) for x in a)
    need(not FORBIDDEN.search(joined.replace("-nic none", "")), f"host mount or network in argv: {joined}")
    return a


def boot(argv, timeout=180):
    t = time.monotonic()
    p = subprocess.run(argv, stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
    serial = p.stdout.decode("latin-1")
    need(p.returncode == 0, f"qemu exit {p.returncode}: {p.stderr.decode('latin-1')[-400:]}")
    lines = [l for l in serial.splitlines() if l.startswith("F9 ")]
    need(lines and lines[0] == "F9 BOOT", f"no boot line: {serial[-400:]!r}")
    need(lines[-1] == "F9 OFF", f"guest did not power off cleanly: {serial[-400:]!r}")
    need(not any(l.startswith("F9 PANIC") for l in lines), f"panic: {serial[-400:]!r}")
    return lines, serial, round(time.monotonic() - t, 2)


class Run:
    def __init__(self, elf, work, out):
        self.elf, self.work, self.out = elf, work, out
        self.results = []

    def log(self, name, serial):
        with open(os.path.join(self.out, f"serial-{name}.txt"), "w") as f:
            f.write(serial)

    def job(self, name, base, inp, scratch, expect, modern=True, base_ro=True):
        drives = [(base, base_ro), (inp, True)] + ([(scratch, False)] if scratch else [])
        before = {p: sha(p) for p, _ in drives if p != scratch}
        lines, serial, secs = boot(qemu_argv(self.elf, drives, modern))
        self.log(name, serial)
        for p, h in before.items():
            need(sha(p) == h, f"{name}: {os.path.basename(p)} changed during the run")
        job = [l for l in lines if l.startswith("F9 JOB")]
        need(len(job) == 1, f"{name}: job lines {job}")
        need(re.fullmatch(expect, job[0]) is not None, f"{name}: {job[0]!r} !~ {expect!r}")
        return lines, secs


def expected_files(base_dir, in_dir):
    rd = lambda d, n: open(os.path.join(d, n), "rb").read()
    return {
        b"words.txt": rd(base_dir, "words.txt"),
        b"greeting.upper": rd(in_dir, "greeting.txt").upper(),
        b"pattern.bin": bytes((i * 31 + 7) & 0xff for i in range(3000)),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    vec = os.path.join(HERE, "vectors")
    pins = json.load(open(os.path.join(vec, "expected.json")))
    work = tempfile.mkdtemp(prefix="f09-")
    r = Run(args.elf, work, args.out)
    res = {}
    p = lambda n: os.path.join(work, n)

    only = [c for c in os.environ.get("F9_CASES", "").split(",") if c]

    def case(name, fn):
        if only and name not in only and name != "staged-input-reproducible":
            return
        try:
            detail = fn()
            res[name] = {"result": "pass", **(detail or {})}
            print(f"PASS {name}")
        except (Fail, twv.Bad) as e:
            res[name] = {"result": "fail", "why": f"{type(e).__name__}: {e}"}
            print(f"FAIL {name}: {type(e).__name__}: {e}")

    # 1. Reproducible staged input: two stagings (the second from a copy with other mtimes
    #    and creation order) give identical bytes, equal to the pinned digests.
    def staging():
        out = {}
        for kind, d in (("base", "base"), ("input", "input")):
            a = twv.stage(kind, os.path.join(vec, d))
            cp = p(f"copy-{d}")
            os.makedirs(cp)
            for n in sorted(os.listdir(os.path.join(vec, d)), reverse=True):
                shutil.copyfile(os.path.join(vec, d, n), os.path.join(cp, n))
                os.utime(os.path.join(cp, n), (1, 1))
            b = twv.stage(kind, cp)
            need(a == b, f"{kind}: staging is not reproducible")
            h = hashlib.sha256(a).hexdigest()
            need(h == pins[kind], f"{kind}: {h} != pinned {pins[kind]}")
            with open(p(f"{d}.img"), "wb") as f:
                f.write(a)
            out[kind] = h
        return out
    case("staged-input-reproducible", staging)

    files = expected_files(os.path.join(vec, "base"), os.path.join(vec, "input"))

    # 2. Positive job A: base + input read, outputs written, base write and past-end read
    #    refused by driver and device, device reset mid-write recovered.
    nonce_a = bytes.fromhex("a1" * 16)
    def job_a():
        with open(p("scratch-a.img"), "wb") as f:
            f.write(twv.scratch(256, nonce_a))
        lines, secs = r.job("job-a", p("base.img"), p("input.img"), p("scratch-a.img"),
                            r"F9 JOB END status=0 records=10 resets=1")
        x = twv.extract(open(p("scratch-a.img"), "rb").read(), nonce_a)
        need(x["state"] == "end" and x["status"] == 0, f"state {x['state']} {x['status']}")
        need(x["files"] == files, f"outputs differ: {sorted(x['files'])}")
        base_words = open(os.path.join(vec, "base", "words.txt"), "rb").read()
        greet = open(os.path.join(vec, "input", "greeting.txt"), "rb").read()
        want_logs = [b"job start",
                     b"sha256 base:words.txt " + hashlib.sha256(base_words).hexdigest().encode(),
                     b"sha256 in:greeting.txt " + hashlib.sha256(greet).hexdigest().encode(),
                     b"base write refused: driver ro, device ioerr",
                     b"short read refused: driver range, device ioerr",
                     b"reset recovered", b"job done"]
        need(x["logs"] == want_logs, f"logs {x['logs']}")
        need("F9 STATS scratch requests=" in "\n".join(lines) and
             any(l.startswith("F9 STATS scratch") and "recoveries=1" in l for l in lines), "no scratch recovery")
        return {"seconds": secs, "scratch_sha256": sha(p("scratch-a.img"))}
    case("job-a", job_a)

    # 3. Teardown: A's scratch is extracted, then deleted; nothing of A survives.
    def teardown_a():
        need(os.path.exists(p("scratch-a.img")), "job-a scratch missing")
        shutil.copyfile(p("scratch-a.img"), p("kept-a.img"))  # only for the stale negative below
        os.remove(p("scratch-a.img"))
        need(not os.path.exists(p("scratch-a.img")), "scratch not removed")
    case("teardown-a", teardown_a)

    # 4. Independent scratch: job B on a fresh scratch sees none of A's output.
    nonce_b = bytes.fromhex("b2" * 16)
    def job_b():
        d = p("input-b")
        os.makedirs(d)
        open(os.path.join(d, "job"), "w").write("log job b\ncopy in:note.txt note.txt\nexit 7\n")
        open(os.path.join(d, "note.txt"), "w").write("only job b\n")
        with open(p("input-b.img"), "wb") as f:
            f.write(twv.stage("input", d))
        with open(p("scratch-b.img"), "wb") as f:
            f.write(twv.scratch(256, nonce_b))
        r.job("job-b", p("base.img"), p("input-b.img"), p("scratch-b.img"),
              r"F9 JOB END status=7 records=2 resets=0")
        img = open(p("scratch-b.img"), "rb").read()
        x = twv.extract(img, nonce_b)
        need(x["files"] == {b"note.txt": b"only job b\n"}, f"files {sorted(x['files'])}")
        need(nonce_a not in img and b"greeting.upper" not in img and b"HELLO FROM" not in img, "A's output visible in B")
        os.remove(p("scratch-b.img"))
    case("job-b-independent-scratch", job_b)

    # 5. Disk full: a job writing more than its scratch holds ends with a `full` terminator;
    #    complete records before it survive and nothing torn follows.
    def disk_full():
        d = p("input-full")
        os.makedirs(d)
        open(os.path.join(d, "job"), "w").write("log start\nfill 2000 one.bin\nfill 9000 two.bin\nlog never\n")
        with open(p("input-full.img"), "wb") as f:
            f.write(twv.stage("input", d))
        with open(p("scratch-full.img"), "wb") as f:
            f.write(twv.scratch(16, nonce_b))
        r.job("disk-full", p("base.img"), p("input-full.img"), p("scratch-full.img"), r"F9 JOB FULL")
        x = twv.extract(open(p("scratch-full.img"), "rb").read(), nonce_b)
        need(x["state"] == "full" and x["records"] == 2, f"{x['state']} {x['records']}")
        need(x["status"] == 96 + 7 + 9000, f"refused bytes {x['status']}")
        need(x["files"] == {b"one.bin": bytes((i * 31 + 7) & 0xff for i in range(2000))}, "partial outputs")
        os.remove(p("scratch-full.img"))
    case("disk-full", disk_full)

    # Negative controls (each must be refused).
    def stale_reuse():
        # A's scratch reused for job C: the guest refuses a non-fresh scratch and the host
        # extractor refuses it for C's nonce.
        nonce_c = bytes.fromhex("c3" * 16)
        r.job("neg-stale-reuse", p("base.img"), p("input.img"), p("kept-a.img"), r"F9 JOB ERR StaleScratch")
        try:
            twv.extract(open(p("kept-a.img"), "rb").read(), nonce_c)
        except twv.Bad as e:
            need("stale" in str(e), str(e))
            return {"extract": str(e)}
        raise Fail("stale scratch accepted for another run")
    case("neg-stale-reuse", stale_reuse)

    def crash():
        d = p("input-crash")
        os.makedirs(d)
        open(os.path.join(d, "job"), "w").write("log partial\ncrash\n")
        with open(p("input-crash.img"), "wb") as f:
            f.write(twv.stage("input", d))
        with open(p("scratch-crash.img"), "wb") as f:
            f.write(twv.scratch(32, nonce_b))
        r.job("neg-crash", p("base.img"), p("input-crash.img"), p("scratch-crash.img"), r"F9 JOB CRASH")
        try:
            twv.extract(open(p("scratch-crash.img"), "rb").read(), nonce_b)
        except twv.Bad as e:
            need("terminator" in str(e), str(e))
            return {"extract": str(e)}
        raise Fail("output without terminator accepted")
    case("neg-crash-no-terminator", crash)

    def writable_base():
        shutil.copyfile(p("base.img"), p("base-rw.img"))
        with open(p("scratch-rw.img"), "wb") as f:
            f.write(twv.scratch(32, nonce_b))
        h = sha(p("base-rw.img"))
        r.job("neg-writable-base", p("base-rw.img"), p("input.img"), p("scratch-rw.img"),
              r'F9 JOB ERR Role\("base writable"\)', base_ro=False)
        need(sha(p("base-rw.img")) == h, "writable base modified")
    case("neg-writable-base", writable_base)

    def legacy():
        with open(p("scratch-l.img"), "wb") as f:
            f.write(twv.scratch(32, nonce_b))
        lines, _ = r.job("neg-legacy", p("base.img"), p("input.img"), p("scratch-l.img"),
                         r"F9 JOB ERR roles", modern=False)
        need(sum("error Version(1)" in l for l in lines) == 3, f"{lines}")
    case("neg-legacy-transport", legacy)

    def truncated():
        img = open(p("input.img"), "rb").read()
        with open(p("input-trunc.img"), "wb") as f:
            f.write(img[:-512])
        with open(p("scratch-t.img"), "wb") as f:
            f.write(twv.scratch(32, nonce_b))
        lines, _ = r.job("neg-truncated-input", p("base.img"), p("input-trunc.img"), p("scratch-t.img"),
                         r"F9 JOB ERR roles")
        need(any(re.fullmatch(rf"F9 DEV \d+ volume Truncated \{{ claims: {len(img) // 512}, device: {len(img) // 512 - 1} \}}", l) for l in lines), f"{lines}")
    case("neg-truncated-input", truncated)

    def no_mount():
        try:
            qemu_argv(args.elf, [("/tmp", False)]) and None
            bad = [QEMU, "-virtfs", "local,path=/tmp"]
            need(FORBIDDEN.search(" ".join(bad)) is not None, "guard misses -virtfs")
        except Fail as e:
            raise e
    case("argv-guard", no_mount)

    shutil.rmtree(work)
    need_all = all(v["result"] == "pass" for v in res.values())
    env = {"qemu": subprocess.run([QEMU, "--version"], capture_output=True, text=True).stdout.splitlines()[0],
           "machine": MACHINE, "elf_sha256": sha(args.elf)}
    with open(os.path.join(args.out, "results.json"), "w") as f:
        json.dump({"cases": res, "environment": env}, f, indent=1, sort_keys=True)
        f.write("\n")
    print("QEMU " + ("PASS" if need_all else "FAIL") + f" {sum(v['result'] == 'pass' for v in res.values())}/{len(res)}")
    return 0 if need_all else 1


if __name__ == "__main__":
    sys.exit(main())
