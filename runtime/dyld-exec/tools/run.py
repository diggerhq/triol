#!/usr/bin/env python3
"""L02-3: run L02's guest dyld on the real Tirol kernel pieces (K02 Mach VM, C05 store and
startup) in QEMU and grade it against L02's own harness.

Usage: run.py [--out DIR] [--timeout S] [--keep-going]

Steps (each prints PASS/FAIL; last line RESULT PASS|FAIL):
  1. Extract L02 (runtime/dyld, its runtime/tlv and kernel/fpsimd inputs) at the pinned
     commit into OUT/l02 and run L02's own tools/run.py there: the harness transcripts.
  2. Build the launch table (every L02 case, same fixtures, layouts, args, mutations) and
     the kernel (kernel/, debug, aarch64-unknown-none-softfloat); boot it once in QEMU.
  3. Per case: decode T0 DATA, normalize with L02's own normalize(), compare with the
     harness transcript of this run and with L02's vectors/v0.json (see README for the
     record mapping).
  4. Negative controls, each graded as if it were pos_chained_s1 and required to FAIL
     with a named check: neg-skip-text-rx kernel (WX_VIOLATION) and the store without
     Inner.framework (missing image).
Original code, Apache-2.0.
"""
import argparse
import hashlib
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
PINS = json.load(open(os.path.join(HERE, "pins.json")))
TARGET = "aarch64-unknown-none-softfloat"
results = []


def step(name, ok, detail=""):
    results.append(ok)
    print(("PASS " if ok else "FAIL ") + name + ((": " + detail) if detail and not ok else ""))
    sys.stdout.flush()


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw).stdout


def extract_l02(dst):
    """L02 at its pinned commit, by path; fetched if the clone lacks it (CI, shallow)."""
    rev = PINS["L02"]["commit"]
    if subprocess.run(["git", "-C", ROOT, "cat-file", "-e", rev + "^{commit}"], capture_output=True).returncode:
        sh(["git", "-C", ROOT, "fetch", "--quiet", "--depth=1", "origin", rev])
    os.makedirs(dst)
    tar = subprocess.run(["git", "-C", ROOT, "archive", rev] + PINS["L02"]["paths"], check=True,
                         capture_output=True).stdout
    subprocess.run(["tar", "-x", "-C", dst], input=tar, check=True)
    return os.path.join(dst, "runtime", "dyld")


def load_module(path):
    spec = importlib.util.spec_from_file_location("l02run", path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def read_tree(root):
    files = {}
    for dp, _, fs in os.walk(root):
        for f in fs:
            p = os.path.join(dp, f)
            files["/" + os.path.relpath(p, root)] = open(p, "rb").read()
    return files


def cases(L, b):
    """The L02 case list (tools/run.py main()), as data: name -> launch parameters."""
    ch = read_tree(os.path.join(b, "chained", "root"))
    cl = read_tree(os.path.join(b, "classic", "root"))
    c6 = {}
    for p, data in ch.items():
        src, dst = os.path.join(b, "c6.in"), os.path.join(b, "c6.out")
        open(src, "wb").write(data)
        sh([sys.executable, "-I", os.path.join(os.path.dirname(L.__file__), "chain64offset.py"), src, dst])
        c6[p] = open(dst, "rb").read()
    neg = {v: os.path.join(b, v, "neg") for v in ["chained", "classic"]}
    rd = lambda v, n: open(os.path.join(neg[v], n), "rb").read()
    inner = L.APP + "/Frameworks/Inner.framework/Inner"
    umbrella = L.APP + "/Frameworks/Umbrella.framework/Umbrella"
    arm64e = bytearray(ch[umbrella])
    arm64e[8:12] = (2).to_bytes(4, "little")
    C = {}

    def case(name, files, lay, lazy=False, args=None, drop=(), replace=None, mutate=None):
        C[name] = dict(files=files, lay=lay, lazy=lazy, args=args or L.ARGS, drop=drop,
                       replace=replace or {}, mutate=mutate)
    case("pos_chained_s1", ch, "s1")
    case("pos_chained_s2", ch, "s2")
    case("pos_chained64off_s2", c6, "s2")
    case("pos_classic_eager_s1", cl, "s1")
    case("pos_classic_lazy_s2", cl, "s2", lazy=True)
    case("pos_status_5", ch, "s2", args=[L.MAIN, "status=5"])
    case("neg_missing_reexported_symbol", ch, "s1", replace={inner: rd("chained", "Inner.noval")})
    case("neg_missing_reexported_symbol_lazy", cl, "s2", lazy=True, replace={inner: rd("classic", "Inner.noval")})
    case("neg_missing_called_symbol", ch, "s2", replace={inner: rd("chained", "Inner.noname")})
    case("neg_missing_called_symbol_lazy", cl, "s1", lazy=True, replace={inner: rd("classic", "Inner.noname")})
    case("neg_missing_framework", ch, "s2", drop=(inner,))
    case("neg_arm64e_unsupported", ch, "s1", replace={umbrella: bytes(arm64e)})
    case("neg_truncated_image", ch, "s2", replace={umbrella: ch[umbrella][:200]})
    case("neg_handoff_version", ch, "s1", mutate="handoff-version")
    # This ticket's missing-image control: pos_chained_s1 with one fixture dylib removed,
    # graded against the pos_chained_s1 expectation (must FAIL).
    case("ctl_drop_inner_s1", ch, "s1", drop=(inner,))
    return C


def store_entries(L, dyld, c):
    e = []
    for p, data in sorted(c["files"].items()):
        if p in c["drop"]:
            continue
        e.append((p, 1 if p == L.MAIN else 2, c["replace"].get(p, data)))
    e.append(("/usr/lib/dyld", 3, dyld))
    return e


def rs(s):
    return json.dumps(s)  # a JSON string literal is a valid Rust string literal here (ASCII)


def write_table(L, dyld, names, C, d):
    """cases.rs for kernel/build.rs: deduplicated blobs and one Case per launch."""
    os.makedirs(os.path.join(d, "blobs"), exist_ok=True)
    blobs, index = [], {}
    out = []
    for name in names:
        c = C[name]
        lay = L.LAYOUTS[c["lay"]]
        files = []
        for p, kind, data in store_entries(L, dyld, c):
            h = hashlib.sha256(data).hexdigest()
            if h not in index:
                f = os.path.join(d, "blobs", h + ".bin")
                open(f, "wb").write(data)
                index[h] = len(blobs)
                blobs.append(f)
            files.append("(%s, %d, %d)" % (rs(p), kind, index[h]))
        lays = ", ".join("0x%x" % lay[k] for k in ["dyld", "store", "handoff", "arena", "arena_size", "stack_top"])
        out.append("    Case { name: %s, lay: [%s], lazy: %s, handoff_version: %d, main: %s,\n"
                   "           args: &[%s], env: &[%s], apple: &[%s],\n           files: &[%s] },"
                   % (rs(name), lays, "true" if c["lazy"] else "false",
                      1 if c["mutate"] == "handoff-version" else 0, rs(L.MAIN),
                      ", ".join(map(rs, c["args"])), ", ".join(map(rs, L.ENV)), ", ".join(map(rs, L.APPLE)),
                      ", ".join(files)))
    text = "// Generated by tools/run.py; do not edit.\n"
    text += "const BLOBS: &[&[u8]] = &[\n%s];\n" % "".join("    include_bytes!(%s),\n" % rs(f) for f in blobs)
    text += "const CASES: &[Case] = &[\n%s\n];\n" % "\n".join(out)
    p = os.path.join(d, "cases.rs")
    open(p, "w").write(text)
    return p


def build_kernel(table, target_dir, features):
    env = dict(os.environ, DYLD_EXEC_CASES=table)
    cmd = ["cargo", "build", "--locked", "--manifest-path", os.path.join(HERE, "kernel", "Cargo.toml"),
           "--target", TARGET, "--target-dir", target_dir]
    if features:
        cmd += ["--features", features]
    p = subprocess.run(cmd, env=env, capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(p.stderr[-2000:])
    return os.path.join(target_dir, TARGET, "debug", "tirol-dyld-exec")


def qemu(elf, log, timeout):
    q = os.environ.get("QEMU", "qemu-system-aarch64")
    cmd = [q, "-machine", "virt-8.2,gic-version=3,virtualization=off,secure=off", "-accel", "tcg",
           "-cpu", "max", "-smp", "1", "-m", "512M", "-display", "none", "-monitor", "none",
           "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", elf]
    t0 = time.monotonic()
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=timeout)
        raw = p.stdout.decode("ascii", "replace")
    except subprocess.TimeoutExpired as e:
        raw = (e.stdout or b"").decode("ascii", "replace") + "\nHOST TIMEOUT\n"
    raw = raw.replace("\r\n", "\n")
    open(log, "w").write(raw)
    i = raw.find("T0 BOOT")
    return (raw[i:] if i >= 0 else raw), time.monotonic() - t0


def parse_t0(serial):
    """Per launch: decoded text (all fds, in order) and its terminal records."""
    launches, order, bad, tail = {}, [], [], []
    lines = serial.strip().split("\n")
    for l in lines:
        f = l.split(" ")
        if f[0] != "T0" or len(f) < 2:
            bad.append(l)
            continue
        if f[1] == "START":
            n = int(f[2])
            launches[n] = {"text": b"", "records": []}
            order.append(n)
        elif f[1] == "DATA":
            launches[int(f[2])]["text"] += bytes.fromhex(f[4] if len(f) > 4 else "")
        elif f[1] in ("EXIT", "SIGNAL", "FAULT", "UNSUPPORTED"):
            launches[int(f[2])]["records"].append(" ".join([f[0], f[1], "N"] + f[3:]))
        elif f[1] in ("BOOT", "CLEAN", "END", "PANIC"):
            tail.append(l)
        else:
            bad.append(l)
    return launches, order, bad, tail


def harness_view(lines):
    """L02 harness transcript -> (program text lines, terminal records in T0 terms).
    'L02 K EXIT status=s' -> 'T0 EXIT N s'; 'L02 K EXIT signal=6' -> 'T0 SIGNAL N 6';
    'T0 UNSUPPORTED 1 w' -> 'T0 UNSUPPORTED N w'; other 'L02 K' lines are harness-only."""
    text, rec = [], []
    for l in lines:
        m = re.match(r"L02 K EXIT status=(\d+)$", l)
        if m:
            rec.append("T0 EXIT N %s" % m.group(1))
        elif re.match(r"L02 K EXIT signal=6$", l):
            rec.append("T0 SIGNAL N 6")
        elif l.startswith("T0 UNSUPPORTED 1 "):
            rec.append("T0 UNSUPPORTED N " + l.split(" ", 3)[3])
        elif not l.startswith("L02 K "):
            text.append(l)
    return text, rec


def same_prefix(a, b):
    """Number of leading lines two transcripts share."""
    return next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))


def named_check(view, want):
    """The first check a transcript fails against an expectation, by name."""
    text, rec = view
    wtext, wrec = want
    if any(r.startswith("T0 FAULT N WX_VIOLATION") for r in rec):
        return "wx_violation"
    # dyld's own launch-time refusal (Mac: "dyld[pid]: Library not loaded: ..."), not a
    # dlopen() error string the program prints.
    missing = lambda ls: any(re.match(r"dyld\[\d+\]: Library not loaded: ", l) for l in ls)
    if missing(text) and not missing(wtext):
        return "missing_image"
    if rec != wrec:
        return "terminal_record"
    if text != wtext:
        i = next(i for i, (a, b) in enumerate(zip(text + [None] * len(wtext), wtext + [None] * len(text))) if a != b)
        return "transcript_line_%d" % i
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "out"))
    ap.add_argument("--timeout", type=float, default=600)
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    for t in ["clang", "ld64.lld", "qemu-system-aarch64", "cargo", "rustc"]:
        try:
            print("TOOL %s: %s" % (t, sh([t, "--version"]).splitlines()[0]))
        except (OSError, subprocess.CalledProcessError) as e:
            print("TOOL %s: missing: %s" % (t, e))

    # 1. L02 at its pin, and its own harness run (the reference transcripts of this run).
    l02 = extract_l02(os.path.join(out, "l02"))
    hout = os.path.join(out, "harness")
    p = subprocess.run([sys.executable, "-I", os.path.join(l02, "tools", "run.py"), "--out", hout, "--timeout", "120"],
                       capture_output=True, text=True)
    open(os.path.join(out, "harness.log"), "w").write(p.stdout + p.stderr)
    last = (p.stdout.strip().splitlines() or [""])[-1]
    step("l02_harness " + last, p.returncode == 0 and last.startswith("RESULT PASS"))
    if p.returncode:
        print("RESULT FAIL")
        return 1
    harness = json.load(open(os.path.join(hout, "result.json")))["cases"]
    vectors = json.load(open(os.path.join(l02, "vectors", "v0.json")))["cases"]
    L = load_module(os.path.join(l02, "tools", "run.py"))
    b = os.path.join(hout, "build")
    dyld = open(os.path.join(b, "dyld"), "rb").read()
    dyld_start = int(next(l.split()[0] for l in sh(["llvm-nm", "--defined-only", os.path.join(b, "dyld")]).splitlines()
                          if l.endswith(" __dyld_start")), 16)
    C = cases(L, b)

    # 2. One boot, every case.
    names = list(C)
    k = os.path.join(out, "kernel")
    try:
        elf = build_kernel(write_table(L, dyld, names, C, os.path.join(k, "table")), os.path.join(k, "target"), "")
        nelf = build_kernel(write_table(L, dyld, ["pos_chained_s1"], C, os.path.join(k, "table-neg")),
                            os.path.join(k, "target-neg"), "neg-skip-text-rx")
    except RuntimeError as e:
        step("kernel_build", False, str(e))
        print("RESULT FAIL")
        return 1
    step("kernel_build", True)
    serial, secs = qemu(elf, os.path.join(out, "serial.txt"), a.timeout)
    print("BOOT %.1fs" % secs)
    launches, order, bad, tail = parse_t0(serial)
    step("t0_well_formed", not bad and order == list(range(1, len(names) + 1)), "; ".join(bad[:3])[:300])
    step("t0_no_panic", not any(t.startswith("T0 PANIC") for t in tail), "; ".join(tail)[:300])
    clean = [t for t in tail if t.startswith("T0 CLEAN")]
    step("t0_clean", bool(clean) and clean[0].startswith("T0 CLEAN 0 0 objects=0 exec_frames=0"), str(clean))
    step("t0_end", tail[-1:] == ["T0 END"] if tail else False)

    # 3. Per case: same transcript as the harness (this run) and as L02's vectors.
    got = {}
    for n, name in enumerate(names, 1):
        lz = launches.get(n, {"text": b"", "records": []})
        regions = L.launch(os.path.join(out, "regions", name), dyld, dyld_start, store_entries(L, dyld, C[name]),
                           L.LAYOUTS[C[name]["lay"]], lazy=C[name]["lazy"], mutate=C[name]["mutate"],
                           args=C[name]["args"])
        text = L.normalize(name, regions, lz["text"].decode("ascii", "replace"))
        view = (text, lz["records"])
        got[name] = {"text": text, "records": lz["records"]}
        if name.startswith("ctl_"):
            continue
        h = harness_view(harness[name]["expect"])
        v = harness_view(vectors[name]["expect"])
        for kind, want in (("harness", h), ("vector", v)):
            chk = named_check(view, want)
            step("%s same_as_%s" % (name, kind), chk is None, chk and "%s (first %d of %d lines identical)" % (
                chk, same_prefix(text, want[0]), len(want[0])))
    # L02's cross-case comparisons, on the real-kernel transcripts.
    t = lambda n: got[n]["text"] + got[n]["records"]
    step("layouts_identical", t("pos_chained_s1") == t("pos_chained_s2"))
    step("format_6_identical_to_format_2", t("pos_chained_s2") == t("pos_chained64off_s2"))
    strip = lambda ls: [l for l in ls if not l.startswith("lazy ")]
    step("classic_identical_to_chained",
         strip(t("pos_classic_eager_s1")) == strip(t("pos_chained_s1")) == strip(t("pos_classic_lazy_s2")))
    unsupported = [r for n in names for r in got[n]["records"] if r.startswith("T0 UNSUPPORTED")]
    step("unsupported_only_where_expected", unsupported == ["T0 UNSUPPORTED N dyld_arm64e"], str(unsupported))

    # 4. Negative controls: graded against pos_chained_s1; the grader must say FAIL.
    want = harness_view(harness["pos_chained_s1"]["expect"])
    c = got["ctl_drop_inner_s1"]
    chk = named_check((c["text"], c["records"]), want)
    print("CONTROL ctl_drop_inner_s1 vs pos_chained_s1: %s (%s)" % ("FAIL" if chk else "PASS", chk))
    step("control_missing_image_fails", chk == "missing_image", str(chk))
    nserial, _ = qemu(nelf, os.path.join(out, "serial-neg-skip-text-rx.txt"), a.timeout)
    nl, _, nbad, _ = parse_t0(nserial)
    nz = nl.get(1, {"text": b"", "records": []})
    regions = L.launch(os.path.join(out, "regions", "neg"), dyld, dyld_start,
                       store_entries(L, dyld, C["pos_chained_s1"]), L.LAYOUTS["s1"])
    nt = L.normalize("neg", regions, nz["text"].decode("ascii", "replace"))
    chk = named_check((nt, nz["records"]), want)
    print("CONTROL neg-skip-text-rx vs pos_chained_s1: %s (%s) records=%s" % ("FAIL" if chk else "PASS", chk, nz["records"]))
    step("control_skip_text_rx_fails", chk == "wx_violation" and not nbad, str(chk))

    with open(os.path.join(out, "result.json"), "w") as f:
        json.dump({"pins": PINS, "cases": got, "boot_seconds": round(secs, 1)}, f, indent=1, sort_keys=True)
    ok = all(results)
    print("RESULT " + ("PASS" if ok else "FAIL") + " (%d steps, %d failed)" % (len(results), results.count(False)))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
