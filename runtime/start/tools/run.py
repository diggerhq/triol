#!/usr/bin/env python3
"""C05 driver: build, launch under QEMU at EL0 with two slide sets, run the negative
controls, and compare slide-normalized transcripts with vectors/v0.json.

Usage: run.py [--out DIR] [--write-vectors] [--timeout S]
Prints one line per step ("PASS name", "FAIL name: detail") and "RESULT PASS|FAIL".
--write-vectors rewrites vectors/v0.json from this run; it never runs implicitly.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(os.path.dirname(HERE))
VECTORS = os.path.join(HERE, "vectors", "v0.json")
MAIN = "/bin/c05prog"
LIBSYS = "/usr/lib/libSystem.B.dylib"
FIX = "/usr/lib/libc05fix.dylib"
DYLD = "/usr/lib/dyld"
DESC_PA = 0x47FF0000
RAM_PA = 0x48000000

SLIDES = {
    # Low set: images in 4..16 GiB, stack below 24 GiB.
    "s1": {"exe": 0x1_0000_0000, "libsys": 0x2_0000_0000, "fix": 0x2_1000_0000,
           "interp": 0x3_0000_0000, "store": 0x5_0000_0000, "handoff": 0x5_8000_0000,
           "stack_top": 0x6_0000_0000},
    # High, unrelated set: every region moves, the stack sits just under 2^47.
    "s2": {"exe": 0x7_2340_0000, "libsys": 0x9_8760_4000, "fix": 0x8_0000_8000,
           "interp": 0xA_BCD0_0000, "store": 0xB_0000_4000, "handoff": 0xC_0000_0000,
           "stack_top": 0x7FFF_FFFF_C000},
}
ARGS = ["/bin/c05prog", "hello world", "tab\there", ""]
ENV = ["A=1", "EMPTY=", "PATH=/usr/bin"]

results = []


def step(name, ok, detail=""):
    results.append(ok)
    print(("PASS " if ok else "FAIL ") + name + ((": " + detail) if detail and not ok else ""))
    sys.stdout.flush()


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw).stdout


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def tstart(out, files, s, extra=(), images=None, interp=None, main=MAIN, args=ARGS):
    images = images if images is not None else [
        (MAIN, files["c05prog"]), (LIBSYS, files["libSystem.B.dylib"]), (FIX, files["libc05fix.dylib"])]
    interp = interp if interp is not None else [(DYLD, files["dyld"])]
    cmd = [files["tstart"], "--main", main, "--out", out]
    for p, f in images:
        cmd += ["--image", p + "=" + f]
    for p, f in interp:
        cmd += ["--interp", p + "=" + f]
    cmd += ["--slide", "%s=0x%x" % (MAIN, s["exe"]), "--slide", "%s=0x%x" % (LIBSYS, s["libsys"]),
            "--slide", "%s=0x%x" % (FIX, s["fix"]), "--interp-slide", "0x%x" % s["interp"],
            "--store-va", "0x%x" % s["store"], "--handoff-va", "0x%x" % s["handoff"],
            "--stack-top", "0x%x" % s["stack_top"]]
    for a in args:
        cmd += ["--arg", a]
    for e in ENV:
        cmd += ["--env", e]
    cmd += list(extra)
    p = subprocess.run(cmd, capture_output=True, text=True)
    line = p.stdout.strip().splitlines()[-1] if p.stdout.strip() else "{}"
    return p.returncode, json.loads(line), p.stderr


def qemu(out, kernel, timeout, trace_pcs=(), *, rtc_base=None, serial_input=None, catalog=None, disk=None, cpu_frames=False):
    ram_bytes = os.path.getsize(os.path.join(out, "ram.bin"))
    if catalog and RAM_PA + ram_bytes > 0x50000000:
        raise ValueError("guest frames overlap child catalog")
    desc_pa = 0x47FC0000 if ram_bytes > 24 << 20 else DESC_PA
    size = os.path.getsize(os.path.join(out, "launch.bin"))
    if cpu_frames:
        if disk or catalog or ram_bytes != 544 << 20:
            raise ValueError("CPU frames require standalone 544 MiB image")
        desc_pa = 0x47F00000
        with open(os.path.join(out, "launch.bin"), "rb") as launch:
            count = int.from_bytes(launch.read(48)[40:48], "little")
        if size != 128 + 24 * count:
            raise ValueError("CPU descriptor length")
    elif ram_bytes > 144 << 20:
        raise ValueError("oversized guest frames")
    if size > RAM_PA - desc_pa:
        raise ValueError("descriptor overlaps guest frames")
    cmd = ["qemu-system-aarch64", "-accel", "tcg", "-M", "virt", "-cpu", "max", "-m", "672" if cpu_frames else "512", "-nographic",
           "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", kernel,
           "-device", "loader,file=%s,addr=0x%x,force-raw=on" % (os.path.join(out, "launch.bin"), desc_pa),
           "-device", "loader,file=%s,addr=0x%x,force-raw=on" % (os.path.join(out, "ram.bin"), RAM_PA)]
    if disk:
        cmd += ["-global", "virtio-mmio.force-legacy=false",
                "-drive", f"file={disk},format=raw,id=d,if=none",
                "-device", "virtio-blk-device,drive=d"]
    if catalog:
        cmd += ["-device", f"loader,file={catalog},addr=0x50000000,force-raw=on"]
    if rtc_base:
        cmd += ["-rtc", "base=" + rtc_base + ",clock=vm"]
    if trace_pcs:
        cmd += ["-d", "cpu,nochain", "-dfilter", ",".join(f"{pc:#x}+4" for pc in trace_pcs),
                "-D", os.path.join(out, "calls.log")]
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=timeout, input=serial_input)
        serial = p.stdout.decode("ascii", "replace")
    except subprocess.TimeoutExpired as e:
        serial = (e.stdout or b"").decode("ascii", "replace") + "C05 HOST TIMEOUT\n"
    serial = serial.replace("\r\n", "\n")
    start = serial.find("C05 K BOOT")
    serial = serial[start:] if start >= 0 else serial
    with open(os.path.join(out, "serial.txt"), "w") as f:
        f.write(serial)
    return serial


def normalizer(launch):
    regions = [(r["name"], int(r["va"], 16), int(r["len"], 16)) for r in launch["regions"]]
    top = int(launch["stack_top"], 16)

    def one(m):
        v = int(m.group(0), 16)
        if v < 0x10000:
            return m.group(0)
        for name, va, n in regions:
            if va <= v < va + n:
                if name == "stack":
                    return "stack_top-0x%x" % (top - v)
                return "%s+0x%x" % (name, v - va)
        return "<unmapped>"
    return lambda text: [re.sub(r"(?<!iss=)0x[0-9a-f]+", one, l) for l in text.strip().splitlines()]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "out"))
    ap.add_argument("--write-vectors", action="store_true")
    ap.add_argument("--timeout", type=float, default=60)
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    shutil.rmtree(out, ignore_errors=True)
    b = os.path.join(out, "build")
    os.makedirs(b)

    tools = {}
    for t in ["clang", "ld64.lld", "ld.lld", "llvm-objdump", "qemu-system-aarch64", "cargo", "rustc"]:
        try:
            tools[t] = sh([t, "--version"]).splitlines()[0]
        except (OSError, subprocess.CalledProcessError) as e:
            tools[t] = "missing: %s" % e
    for k, v in tools.items():
        print("TOOL %s: %s" % (k, v))

    # build ------------------------------------------------------------------------
    try:
        for s in ["fixtures/build.sh", "guest/build.sh", "harness/build.sh"]:
            sh(["sh", os.path.join(HERE, s), b])
        sh(["cargo", "build", "--locked", "-q", "--bin", "tstart"], cwd=HERE)
    except subprocess.CalledProcessError as e:
        step("build", False, (e.stderr or "").strip()[-400:])
        print("RESULT FAIL")
        return 1
    step("build", True)
    files = {n: os.path.join(b, n) for n in ["c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf"]}
    files["tstart"] = os.path.join(HERE, "target", "debug", "tstart")
    hashes = {n: sha(files[n]) for n in ["c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf"]}
    hashes["kernel.bin"] = sha(os.path.join(b, "kernel.bin"))
    for n, h in hashes.items():
        print("SHA256 %s %s" % (n, h))

    # static: the startup never names x18 and never touches FP/SIMD registers --------
    dis = sh(["llvm-objdump", "-d", "--no-show-raw-insn", files["dyld"]])
    insns = [l.split(":", 1)[1] for l in dis.splitlines() if re.match(r"^\s+[0-9a-f]+:", l)]
    x18 = [i.strip() for i in insns if re.search(r"\b[xw]18\b", i)]
    fp = [i.strip() for i in insns if re.search(r"\b[qdsvhb][0-9]+\b|fpcr|fpsr", i)]
    step("startup_no_x18", not x18, "; ".join(x18[:4]))
    step("startup_no_fpsimd", not fp, "; ".join(fp[:4]))
    step("startup_instructions_seen", len(insns) > 50, str(len(insns)))

    # Code addresses are reported against each image's own symbols ("dyld:_tstart_main_ret",
    # "c05prog:_store_write_probe"), never as a bare __TEXT offset: where the compiler
    # places code is not part of the contract, and differs between clang releases.
    textsyms = {}
    for n in ["c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld"]:
        seg = sh(["llvm-objdump", "--macho", "--private-headers", files[n]])
        text_va = int(re.search(r"segname __TEXT\s+vmaddr (0x[0-9a-f]+)", seg).group(1), 16)
        ss = []
        for l in sh(["llvm-nm", "-n", "--defined-only", files[n]]).splitlines():
            f = l.split()
            if len(f) == 3 and f[1] in "Tt" and not f[2].startswith("__mh_"):
                ss.append((int(f[0], 16) - text_va, f[2]))
        textsyms[n] = ss

    def symbolize(lines):
        def one(m):
            n, off = m.group(1), int(m.group(2), 16)
            best = None
            for so, name in textsyms.get(n, []):
                if so <= off:
                    best = (so, name)
            if best is None:
                return m.group(0)
            return "%s:%s" % (n, best[1]) + ("+0x%x" % (off - best[0]) if off != best[0] else "")
        return [re.sub(r"([A-Za-z0-9_.]+):__TEXT\+0x([0-9a-f]+)", one, l) for l in lines]

    vectors = {}
    if os.path.exists(VECTORS):
        with open(VECTORS) as f:
            vectors = json.load(f)
    got = {}

    def guest_case(name, s, extra=(), args=ARGS, timeout=a.timeout):
        d = os.path.join(out, name)
        rc, launch, err = tstart(d, files, s, extra=extra, args=args)
        if rc != 0:
            step(name, False, "tstart refused: %s %s" % (launch, err.strip()[-200:]))
            return None
        lines = symbolize(normalizer(launch)(qemu(d, files["kernel.elf"], timeout)))
        got[name] = {"expect": lines}
        want = vectors.get("cases", {}).get(name, {}).get("expect")
        if want is None:
            step(name, a.write_vectors, "no vector")
        else:
            diff = [(i, w, g) for i, (w, g) in enumerate(zip(want + [""] * len(lines), lines + [""] * len(want))) if w != g]
            step(name, not diff and len(want) == len(lines),
                 "first divergence line %d: want %r got %r" % diff[0] if diff else "length")
        return lines

    # positive: two slide sets, identical after normalization ------------------------
    t1 = guest_case("run_s1", SLIDES["s1"])
    t2 = guest_case("run_s2", SLIDES["s2"])
    step("slides_identical", t1 is not None and t1 == t2)
    for t in (t1, t2):
        if t:
            ok = "C05 K EXIT status=37 via=libSystem" in "\n".join(t) and "status_candidate=0x25" in t
            step("return_to_exit_37", ok)
    guest_case("status_5", SLIDES["s2"], args=["/bin/c05prog", "status=5"])

    # I02 needs 39 store slots. Stage additional copies of a real fixture dylib
    # under distinct paths, leaving dyld last so EL0 must scan the extended table.
    def capacity(count):
        images = [(MAIN, files["c05prog"]), (LIBSYS, files["libSystem.B.dylib"]),
                  (FIX, files["libc05fix.dylib"])]
        images.extend(("/usr/lib/system/lib%02d.dylib" % i, files["libc05fix.dylib"])
                      for i in range(4, count))
        d = os.path.join(out, "store_%d" % count)
        rc, launch, _ = tstart(d, files, SLIDES["s1"], images=images)
        if count == 65:
            step("store_full_65", rc == 1 and launch.get("reason") == "store"
                 and launch.get("detail") == 'Store { path: "/usr/lib/dyld", why: "too many entries" }'
                 and not os.path.exists(os.path.join(d, "launch.bin")), str(launch))
            return
        if rc:
            step("store_%d" % count, False, str(launch))
            return
        lines = symbolize(normalizer(launch)(qemu(d, files["kernel.elf"], a.timeout)))
        # Only the mapped page count changes relative to the existing launch.
        enter = "C05 K ENTER pages=%d fp=on" % launch["pages"]
        ok = t1 and lines == t1[:1] + [enter] + t1[2:]
        step("store_%d" % count, bool(ok), str(lines[-2:]))

    for count in (39, 64, 65):
        capacity(count)

    # guest-side negative controls -----------------------------------------------------
    guest_case("neg_store_write", SLIDES["s1"], args=["/bin/c05prog", "store-write"])
    guest_case("neg_fp_disabled", SLIDES["s2"], extra=["--fp-off"])
    guest_case("neg_handoff_version", SLIDES["s1"], extra=["--mutate", "handoff-version"])
    guest_case("neg_handoff_main_path", SLIDES["s2"], extra=["--mutate", "handoff-main-path"])
    guest_case("neg_argv_unterminated", SLIDES["s1"], extra=["--mutate", "argv-unterminated"])
    guest_case("neg_sp_misaligned", SLIDES["s2"], extra=["--mutate", "sp-misalign"])

    # host-side refusals: interpreter paths never reach the host ------------------------
    def patched_dylinker(newpath):
        data = bytearray(open(files["c05prog"], "rb").read())
        old = b"/usr/lib/dyld\0"
        i = data.find(old)
        assert i > 0 and len(newpath) + 1 <= 20, newpath
        data[i:i + 20] = (newpath.encode() + b"\0").ljust(20, b"\0")
        p = os.path.join(b, "c05prog." + re.sub(r"[^a-z]", "_", newpath))
        open(p, "wb").write(data)
        return p

    hostdyld = os.path.join("/tmp", "c05hostdyld")
    shutil.copy(files["dyld"], hostdyld)  # a real, valid interpreter file on the host
    std = [(LIBSYS, files["libSystem.B.dylib"]), (FIX, files["libc05fix.dylib"])]
    refusals = {
        "ref_interp_near_miss": dict(images=[(MAIN, patched_dylinker("/usr/lib/dyle"))] + std),
        "ref_interp_near_miss_in_store": dict(images=[(MAIN, patched_dylinker("/usr/lib/dyle"))] + std,
                                              interp=[("/usr/lib/dyle", files["dyld"])]),
        "ref_interp_host_file": dict(images=[(MAIN, patched_dylinker(hostdyld))] + std),
        "ref_interp_etc_passwd": dict(images=[(MAIN, patched_dylinker("/etc/passwd"))] + std),
        "ref_interp_relative": dict(images=[(MAIN, patched_dylinker("../lib/dyld"))] + std),
        "ref_interp_absent": dict(interp=[]),
        "ref_interp_wrong_kind": dict(interp=[], images=None),
        "ref_interp_bad_shape": dict(interp=[(DYLD, files["libc05fix.dylib"])]),
        "ref_overlap": dict(extra=["--interp-slide", "0x%x" % SLIDES["s1"]["libsys"]]),
    }
    refusals["ref_interp_wrong_kind"]["images"] = [
        (MAIN, files["c05prog"]), (DYLD, files["dyld"])] + std
    for name, kw in refusals.items():
        d = os.path.join(out, name)
        rc, res, err = tstart(d, files, SLIDES["s1"], **kw)
        r = {"status": res.get("status"), "reason": res.get("reason")}
        got[name] = {"refusal": r}
        made = os.path.exists(os.path.join(d, "launch.bin"))
        want = vectors.get("cases", {}).get(name, {}).get("refusal")
        step(name, rc == 1 and not made and (want == r or (want is None and a.write_vectors)),
             "rc=%d got %s want %s %s" % (rc, r, want, err.strip()[-200:]))
    os.remove(hostdyld)

    if a.write_vectors:
        with open(VECTORS, "w") as f:
            json.dump({"v": 0, "note": "C05 expected transcripts (slide-normalized) and refusals; "
                       "regenerate only with tools/run.py --write-vectors after review",
                       "cases": got}, f, indent=1, sort_keys=True)
            f.write("\n")
    with open(os.path.join(out, "result.json"), "w") as f:
        json.dump({"tools": tools, "sha256": hashes, "cases": got}, f, indent=1, sort_keys=True)
    ok = all(results)
    print("RESULT " + ("PASS" if ok else "FAIL") + " (%d steps, %d failed)" % (len(results), results.count(False)))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
