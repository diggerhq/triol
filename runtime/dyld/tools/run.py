#!/usr/bin/env python3
"""L02 driver: build the guest dyld, the harness kernel and the fixtures; launch each case
under QEMU (virt, TCG, 16 KiB pages, EL0) with the guest dyld doing all linking; compare
normalized serial transcripts with vectors/v0.json.

Usage: run.py [--out DIR] [--write-vectors] [--timeout S] [--only NAME]
Prints "PASS name" / "FAIL name: detail" per step, then "RESULT PASS|FAIL".
--write-vectors rewrites vectors/v0.json from this run; it never runs implicitly.
The host does only what a kernel's exec does for an interpreter: map /usr/lib/dyld, the
image store (TST0, read-only), the handoff page (TDH0) and the stack. Original code,
Apache-2.0.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
VECTORS = os.path.join(HERE, "vectors", "v0.json")
PG = 0x4000
DESC_PA = 0x47F00000
RAM_PA = 0x48000000
RAM_MAX = 0x50000000 - RAM_PA
DESC_MAGIC = 0x3044434E55414C54
APP = "/Applications/Demo.app/Contents"
MAIN = APP + "/MacOS/Demo"
PID = 77
ARGS = [MAIN, "hello world"]
ENV = ["A=1", "PATH=/usr/bin"]
APPLE = ["executable_path=" + MAIN]

# Two unrelated layouts: every region moves; the transcripts must be identical.
LAYOUTS = {
    "s1": dict(dyld=0x1_8000_0000, store=0x1_C000_0000, handoff=0x1_F000_0000,
               arena=0x2_0000_0000, arena_size=0x1_0000_0000, stack_top=0x6_0000_0000),
    "s2": dict(dyld=0x9_8764_C000, store=0xB_0000_4000, handoff=0x7_0000_8000,
               arena=0x3F_1234_0000, arena_size=0x2_0000_0000, stack_top=0x7FFF_FFFF_C000),
}
STACK_PAGES = 16

results = []


def step(name, ok, detail=""):
    results.append(ok)
    print(("PASS " if ok else "FAIL ") + name + ((": " + detail) if detail and not ok else ""))
    sys.stdout.flush()


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw).stdout


def sha(data):
    return hashlib.sha256(data).hexdigest()


def segments(data):
    ncmds = struct.unpack_from("<I", data, 16)[0]
    off, out = 32, []
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", data, off)
        if cmd == 0x19:
            name = data[off + 8:off + 24].rstrip(b"\0").decode()
            vmaddr, vmsize, fileoff, filesize, _, initprot = struct.unpack_from("<QQQQii", data, off + 24)
            out.append((name, vmaddr, vmsize, fileoff, filesize, initprot))
        off += size
    return out


def store_blob(entries):
    """TST0: header (magic, version 0, n, total), 32-byte entries, paths, data (8-aligned)."""
    n = len(entries)
    paths = b""
    poffs = []
    hdr = 16 + 32 * n
    for p, _, _ in entries:
        poffs.append(hdr + len(paths))
        paths += p.encode() + b"\0"
    body = hdr + len(paths)
    datas, doffs = b"", []
    for _, _, d in entries:
        pad = (-(body + len(datas))) % 8
        datas += b"\0" * pad
        doffs.append(body + len(datas))
        datas += d
    total = body + len(datas)
    out = struct.pack("<IIII", 0x30545354, 0, n, total)
    for (p, kind, d), po, do in zip(entries, poffs, doffs):
        out += struct.pack("<IIIIQQ", po, len(p.encode()), kind, 0, do, len(d))
    return out + paths + datas


class Launch:
    def __init__(self):
        self.pages = []  # (va, perm, bytes)
        self.regions = []

    def region(self, name, va, data, perm):
        n = (len(data) + PG - 1) // PG
        data = data + b"\0" * (n * PG - len(data))
        for i in range(n):
            self.pages.append((va + i * PG, perm, data[i * PG:(i + 1) * PG]))
        self.regions.append((name, va, n * PG))

    def write(self, d, pc, sp, x0):
        ram = b"".join(p[2] for p in self.pages)
        assert len(ram) <= RAM_MAX, "launch too large"
        desc = struct.pack("<16Q", DESC_MAGIC, pc, sp, x0, 0, len(self.pages), 0, PID, *([0] * 8))
        for i, (va, perm, _) in enumerate(self.pages):
            desc += struct.pack("<QQQ", va, RAM_PA + i * PG, perm)
        assert len(desc) <= RAM_PA - DESC_PA
        open(os.path.join(d, "launch.bin"), "wb").write(desc)
        open(os.path.join(d, "ram.bin"), "wb").write(ram)


def stack_block(top, args, env, apple):
    """argc, argv..., 0, envp..., 0, apple..., 0 at sp; strings above it."""
    strings, ptrs = b"", []
    base = top - STACK_PAGES * PG
    # Strings at the top of the stack region.
    blob = b"".join(s.encode() + b"\0" for s in args + env + apple)
    sbase = (top - 64 - len(blob)) & ~15
    off = 0
    for s in args + env + apple:
        ptrs.append(sbase + off)
        off += len(s.encode()) + 1
    strings = blob
    a, e = len(args), len(env)
    words = [a] + ptrs[:a] + [0] + ptrs[a:a + e] + [0] + ptrs[a + e:] + [0]
    sp = (sbase - 8 * len(words)) & ~15
    mem = bytearray(STACK_PAGES * PG)
    struct.pack_into("<%dQ" % len(words), mem, sp - base, *words)
    mem[sbase - base:sbase - base + len(strings)] = strings
    return base, bytes(mem), sp


def launch(d, dyld, dyld_start, store_entries, lay, lazy=False, mutate=None, main=MAIN, args=ARGS):
    os.makedirs(d, exist_ok=True)
    L = Launch()
    for name, vmaddr, vmsize, fileoff, filesize, initprot in segments(dyld):
        if vmsize == 0:
            continue
        perm = {5: 5, 3: 3, 1: 1}[initprot]
        L.region("dyld" if name == "__TEXT" else "dyld" + name, lay["dyld"] + vmaddr,
                 dyld[fileoff:fileoff + filesize] + b"\0" * (vmsize - filesize), perm)
    store = store_blob(store_entries)
    L.region("store", lay["store"], store, 1)
    mp = main.encode()
    h = struct.pack("<IHHIIQQQQQIIQ", 0x30484454, 0, 72, 72 + len(mp) + 1, 1 if lazy else 0, PG,
                    lay["store"], len(store), lay["arena"], lay["arena_size"], 72, len(mp), lay["dyld"]) + mp + b"\0"
    if mutate == "handoff-version":
        h = h[:4] + struct.pack("<H", 1) + h[6:]
    L.region("handoff", lay["handoff"], h, 1)
    sbase, smem, sp = stack_block(lay["stack_top"], args, ENV, APPLE)
    L.region("stack", sbase, smem, 3)
    L.regions.append(("arena", lay["arena"], lay["arena_size"]))
    L.write(d, lay["dyld"] + dyld_start, sp, lay["handoff"])
    return L


def qemu(d, kernel, timeout):
    cmd = ["qemu-system-aarch64", "-M", "virt", "-cpu", "max", "-m", "512", "-nographic",
           "-monitor", "none", "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", kernel,
           "-device", "loader,file=%s,addr=0x%x,force-raw=on" % (os.path.join(d, "launch.bin"), DESC_PA),
           "-device", "loader,file=%s,addr=0x%x,force-raw=on" % (os.path.join(d, "ram.bin"), RAM_PA)]
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=timeout)
        serial = p.stdout.decode("ascii", "replace")
    except subprocess.TimeoutExpired as e:
        serial = (e.stdout or b"").decode("ascii", "replace") + "L02 HOST TIMEOUT\n"
    serial = serial.replace("\r\n", "\n")
    i = serial.find("L02 K BOOT")
    serial = serial[i:] if i >= 0 else serial
    open(os.path.join(d, "serial.txt"), "w").write(serial)
    return serial


def normalize(case, L, text):
    regions = L.regions

    def addr(m):
        v = int(m.group(0), 16)
        if v < 0x10000:
            return m.group(0)
        for name, va, n in regions:
            if va <= v < va + n:
                return "%s+0x%x" % (name, v - va)
        return "<unmapped>"
    out = []
    for l in text.strip().splitlines():
        l = re.sub(r"^(L02 K ENTER boot_pages)=\d+", r"\1=N", l)
        if l.startswith("L02 K STATS"):
            l = re.sub(r"(mmap|mprotect|munmap|frames_in_use|frames_peak)=\d+", r"\1=N", l)
        l = re.sub(r"<[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}>", "<UUID>", l)
        l = re.sub(r"(?<!code=)0x[0-9a-f]+", addr, l)
        out.append(l)
        m = re.match(r"L02 K ABORT ns=6 code=0x7f payload=(\S+)$", l)
        if m:
            # T0 v0 addendum: "T0 UNSUPPORTED <launch> <what>"; one launch per boot.
            out.append("T0 UNSUPPORTED 1 %s" % ("dyld_" + m.group(1))[:32])
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(HERE, "out"))
    ap.add_argument("--write-vectors", action="store_true")
    ap.add_argument("--timeout", type=float, default=120)
    ap.add_argument("--only")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    shutil.rmtree(out, ignore_errors=True)
    b = os.path.join(out, "build")
    os.makedirs(b)

    tools = {}
    for t in ["clang", "ld64.lld", "ld.lld", "llvm-objdump", "llvm-nm", "qemu-system-aarch64"]:
        try:
            tools[t] = sh([t, "--version"]).splitlines()[0]
        except (OSError, subprocess.CalledProcessError) as e:
            tools[t] = "missing: %s" % e
    for k, v in tools.items():
        print("TOOL %s: %s" % (k, v))

    try:
        for s in ["guest/build.sh", "harness/build.sh", "fixtures/build.sh"]:
            sh(["sh", os.path.join(HERE, s), b])
    except subprocess.CalledProcessError as e:
        step("build", False, (e.stderr or "").strip()[-600:])
        print("RESULT FAIL")
        return 1
    step("build", True)
    dyld = open(os.path.join(b, "dyld"), "rb").read()
    kernel = os.path.join(b, "kernel.elf")
    syms = {l.split()[2]: int(l.split()[0], 16) for l in sh(["llvm-nm", "--defined-only", os.path.join(b, "dyld")]).splitlines()
            if len(l.split()) == 3}
    dyld_start = syms["__dyld_start"]

    # The guest dyld must not need fixups itself: nothing runs before it to apply them.
    info = sh(["llvm-objdump", "--macho", "--rebase", "--bind", "--lazy-bind", "--weak-bind", os.path.join(b, "dyld")])
    step("dyld_needs_no_fixups", not re.search(r"^__(DATA|TEXT)", info, re.M))
    dis = sh(["llvm-objdump", "-d", "--no-show-raw-insn", os.path.join(b, "dyld")])
    x18 = [l for l in dis.splitlines() if re.search(r"\b[xw]18\b", l)]
    step("dyld_never_names_x18", not x18, "; ".join(x18[:3]))

    # Fixture trees: chained (format 2), chained converted to 64_OFFSET (6), classic.
    variants = {}
    for v in ["chained", "classic"]:
        root = os.path.join(b, v, "root")
        files = {}
        for dp, _, fs in os.walk(root):
            for f in fs:
                p = os.path.join(dp, f)
                files["/" + os.path.relpath(p, root)] = open(p, "rb").read()
        variants[v] = files
    c6 = {}
    for p, data in variants["chained"].items():
        src = os.path.join(b, "c6.in")
        dst = os.path.join(b, "c6.out")
        open(src, "wb").write(data)
        sh([sys.executable, "-I", os.path.join(HERE, "tools", "chain64offset.py"), src, dst])
        c6[p] = open(dst, "rb").read()
    variants["chained64off"] = c6
    neg = {v: os.path.join(b, v, "neg") for v in ["chained", "classic"]}

    hashes = {"dyld": sha(dyld), "kernel.elf": sha(open(kernel, "rb").read())}
    for v, files in sorted(variants.items()):
        for p, data in sorted(files.items()):
            hashes["%s:%s" % (v, p)] = sha(data)
    for n, h in sorted(hashes.items()):
        print("SHA256 %s %s" % (n, h))

    def entries(files, drop=(), replace=None):
        e = []
        for p, data in sorted(files.items()):
            if p in drop:
                continue
            if replace and p in replace:
                data = replace[p]
            kind = 1 if p == MAIN else 2
            e.append((p, kind, data))
        e.append(("/usr/lib/dyld", 3, dyld))
        return e

    vectors = {}
    if os.path.exists(VECTORS):
        vectors = json.load(open(VECTORS))
    got = {}

    def case(name, files, lay, **kw):
        if a.only and not re.search(a.only, name):
            return None
        d = os.path.join(out, name)
        drop = kw.pop("drop", ())
        replace = kw.pop("replace", None)
        L = launch(d, dyld, dyld_start, entries(files, drop, replace), LAYOUTS[lay], **kw)
        lines = normalize(name, L, qemu(d, kernel, a.timeout))
        got[name] = {"expect": lines}
        want = vectors.get("cases", {}).get(name, {}).get("expect")
        if want is None:
            step(name, a.write_vectors, "no vector")
        else:
            diff = [(i, w, g) for i, (w, g) in enumerate(zip(want + [""] * len(lines), lines + [""] * len(want))) if w != g]
            step(name, not diff, "first divergence line %d: want %r got %r" % diff[0] if diff else "")
        return lines

    ch, cl = variants["chained"], variants["classic"]
    inner = APP + "/Frameworks/Inner.framework/Inner"
    umbrella = APP + "/Frameworks/Umbrella.framework/Umbrella"

    # Positive: every fixup format, lazy and eager binding, two layouts.
    t = {}
    t["chained_s1"] = case("pos_chained_s1", ch, "s1")
    t["chained_s2"] = case("pos_chained_s2", ch, "s2")
    t["c6_s2"] = case("pos_chained64off_s2", c6, "s2")
    t["classic_s1"] = case("pos_classic_eager_s1", cl, "s1")
    t["lazy_s2"] = case("pos_classic_lazy_s2", cl, "s2", lazy=True)
    case("pos_status_5", ch, "s2", args=[MAIN, "status=5"])
    if not a.only:
        step("layouts_identical", t["chained_s1"] == t["chained_s2"])
        step("format_6_identical_to_format_2", t["chained_s2"] == t["c6_s2"])
        strip = lambda ls: [l for l in ls if not l.startswith("lazy ")]
        step("classic_identical_to_chained", strip(t["classic_s1"]) == strip(t["chained_s1"]) == strip(t["lazy_s2"]))

    # Negative: each must stop before main with a Mac-class message, not crash later.
    noval = {v: open(os.path.join(neg[v], "Inner.noval"), "rb").read() for v in neg}
    case("neg_missing_reexported_symbol", ch, "s1", replace={inner: noval["chained"]})
    case("neg_missing_reexported_symbol_lazy", cl, "s2", lazy=True, replace={inner: noval["classic"]})
    noname = {v: open(os.path.join(neg[v], "Inner.noname"), "rb").read() for v in neg}
    case("neg_missing_called_symbol", ch, "s2", replace={inner: noname["chained"]})
    case("neg_missing_called_symbol_lazy", cl, "s1", lazy=True, replace={inner: noname["classic"]})
    case("neg_missing_framework", ch, "s2", drop=(inner,))
    arm64e = bytearray(ch[umbrella])
    struct.pack_into("<I", arm64e, 8, 2)  # CPU_SUBTYPE_ARM64E
    case("neg_arm64e_unsupported", ch, "s1", replace={umbrella: bytes(arm64e)})
    case("neg_truncated_image", ch, "s2", replace={umbrella: ch[umbrella][:200]})
    case("neg_handoff_version", ch, "s1", mutate="handoff-version")

    if a.write_vectors:
        os.makedirs(os.path.dirname(VECTORS), exist_ok=True)
        with open(VECTORS, "w") as f:
            json.dump({"v": 0, "note": "L02 expected transcripts (layout-normalized); regenerate only with "
                       "tools/run.py --write-vectors after reviewing every changed line",
                       "cases": got}, f, indent=1, sort_keys=True)
            f.write("\n")
    with open(os.path.join(out, "result.json"), "w") as f:
        json.dump({"tools": tools, "sha256": hashes, "cases": got}, f, indent=1, sort_keys=True)
    ok = all(results)
    print("RESULT " + ("PASS" if ok else "FAIL") + " (%d steps, %d failed)" % (len(results), results.count(False)))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
