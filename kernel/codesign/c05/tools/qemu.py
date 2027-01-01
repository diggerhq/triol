#!/usr/bin/env python3
"""K08 on C05: a signed Mac program launched by C05 and run at EL0 in QEMU.

Builds C05's fixtures, interpreter and EL1 test harness (runtime/start, unchanged), signs
c05prog ad hoc with tools/adhoc_sign.py (and with rcodesign when on PATH), then for each
case runs examples/qemu_k08.rs (C05 launch + K08 page check of what was mapped) and,
when the task may run, boots the harness. Reference: C05's own tstart launch of the
unsigned program; the signed program's serial transcript must equal it.
Prints PASS/FAIL lines and RESULT; exit 0 only on PASS.
"""
import json, os, shutil, struct, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CS = os.path.dirname(HERE)
START = os.path.normpath(os.path.join(CS, "..", "..", "runtime", "start"))
DESC_PA, RAM_PA = 0x47FF0000, 0x48000000
SETS = {
    "s1": [0x1_0000_0000, 0x2_0000_0000, 0x2_1000_0000, 0x3_0000_0000, 0x5_0000_0000, 0x5_8000_0000, 0x6_0000_0000],
    "s2": [0x7_2340_0000, 0x9_8760_4000, 0x8_0000_8000, 0xA_BCD0_0000, 0xB_0000_4000, 0xC_0000_0000, 0x7FFF_FFFF_C000],
}
ARGS = ["/bin/c05prog", "hello world", "tab\there", ""]
ENV = ["A=1", "EMPTY=", "PATH=/usr/bin"]
ok_all = []


def step(name, ok, detail=""):
    ok_all.append(ok)
    print(("PASS " if ok else "FAIL ") + name + ((": " + detail) if detail and not ok else ""), flush=True)


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, **kw).stdout


def qemu(d, kernel):
    cmd = ["qemu-system-aarch64", "-M", "virt", "-cpu", "max", "-m", "512", "-nographic", "-monitor", "none",
           "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", kernel,
           "-device", "loader,file=%s,addr=0x%x,force-raw=on" % (os.path.join(d, "launch.bin"), DESC_PA),
           "-device", "loader,file=%s,addr=0x%x,force-raw=on" % (os.path.join(d, "ram.bin"), RAM_PA)]
    try:
        s = subprocess.run(cmd, capture_output=True, timeout=60).stdout.decode("ascii", "replace")
    except subprocess.TimeoutExpired as e:
        s = (e.stdout or b"").decode("ascii", "replace") + "K08 HOST TIMEOUT\n"
    s = s.replace("\r\n", "\n")
    s = s[s.find("C05 K BOOT"):] if "C05 K BOOT" in s else s
    open(os.path.join(d, "serial.txt"), "w").write(s)
    return s


def text_offset(path):
    """File offset of __TEXT,__text."""
    b = open(path, "rb").read()
    ncmds = struct.unpack_from("<I", b, 16)[0]
    off = 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, off)
        if cmd == 0x19:
            for i in range(struct.unpack_from("<I", b, off + 64)[0]):
                s = off + 72 + 80 * i
                if b[s:s + 16].rstrip(b"\0") == b"__text":
                    return struct.unpack_from("<I", b, s + 48)[0]
        off += size
    raise SystemExit("no __text")


def main():
    out = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "out"))
    shutil.rmtree(out, ignore_errors=True)
    b = os.path.join(out, "build")
    os.makedirs(b)
    for s in ["fixtures/build.sh", "guest/build.sh", "harness/build.sh"]:
        sh(["sh", os.path.join(START, s), b])
    sh(["cargo", "build", "--locked", "-q", "--bin", "tstart"], cwd=START)
    sh(["cargo", "build", "--locked", "-q", "--example", "qemu_k08"], cwd=HERE)
    tstart = os.path.join(START, "target", "debug", "tstart")
    ex = os.path.join(HERE, "target", "debug", "examples", "qemu_k08")
    kernel = os.path.join(b, "kernel.elf")

    progs = {"unsigned": os.path.join(b, "c05prog")}
    progs["adhoc"] = os.path.join(b, "c05prog.adhoc")
    shutil.copy(progs["unsigned"], progs["adhoc"])
    print(sh([sys.executable, "-I", os.path.join(CS, "tools", "adhoc_sign.py"), progs["adhoc"], "c05prog"]).strip())
    if shutil.which("rcodesign"):
        progs["rcodesign"] = os.path.join(b, "c05prog.rcodesign")
        shutil.copy(progs["unsigned"], progs["rcodesign"])
        sh(["rcodesign", "sign", progs["rcodesign"]])
        print("signer " + sh(["rcodesign", "--version"]).strip())
    else:
        print("NOT RUN rcodesign-signed case (rcodesign not on PATH)")
    flip_at = text_offset(progs["adhoc"]) + 4
    progs["flipped"] = os.path.join(b, "c05prog.flipped")
    d = bytearray(open(progs["adhoc"], "rb").read())
    d[flip_at] ^= 1
    open(progs["flipped"], "wb").write(d)
    print("flip __text byte at file offset 0x%x" % flip_at)
    ind = {}
    for n in ["adhoc", "rcodesign"]:
        if n in progs:
            j = json.loads(sh([sys.executable, "-I", os.path.join(CS, "tools", "independent.py"), progs[n]]))
            ind[n] = j["cdhash"]
    for n, p in sorted(progs.items()):
        print("SHA256 %s %s" % (n, sh(["sha256sum", p]).split()[0]))

    def k08(prog, d, s, mode):
        r = subprocess.run([ex, b, progs[prog], d, s, mode], capture_output=True, text=True)
        print("  " + "\n  ".join(r.stdout.strip().splitlines()), flush=True)
        return r

    def csflags(r, tag):
        line = [l for l in r.stdout.splitlines() if l.startswith(tag)][0]
        return int(line.split("csflags=")[1].split()[0], 16)

    for name, s in SETS.items():
        ref = os.path.join(out, name, "ref")
        cmd = [tstart, "--main", "/bin/c05prog", "--out", ref]
        for p, f in [("/bin/c05prog", "c05prog"), ("/usr/lib/libSystem.B.dylib", "libSystem.B.dylib"),
                     ("/usr/lib/libc05fix.dylib", "libc05fix.dylib")]:
            cmd += ["--image", "%s=%s" % (p, os.path.join(b, f))]
        cmd += ["--interp", "/usr/lib/dyld=" + os.path.join(b, "dyld")]
        for p, v in zip(["/bin/c05prog", "/usr/lib/libSystem.B.dylib", "/usr/lib/libc05fix.dylib"], s):
            cmd += ["--slide", "%s=0x%x" % (p, v)]
        cmd += ["--interp-slide", hex(s[3]), "--store-va", hex(s[4]), "--handoff-va", hex(s[5]), "--stack-top", hex(s[6])]
        for x in ARGS:
            cmd += ["--arg", x]
        for x in ENV:
            cmd += ["--env", x]
        sh(cmd)
        r_ref = qemu(ref, kernel)
        step("%s_c05_reference_exit_37" % name, "C05 K EXIT status=37 via=libSystem" in r_ref)

        # Positive: signed programs load, every mapped executable page verifies, run at EL0.
        for prog in [p for p in ["adhoc", "rcodesign"] if p in progs]:
            d = os.path.join(out, name, prog)
            print("CASE %s %s enforce" % (name, prog))
            r = k08(prog, d, name, "enforce")
            if r.returncode == 6:
                print("BLOCKED C05 guest load: C03/C05 refuse LC_CODE_SIGNATURE (cmd 0x1d); needs 0x1d in "
                      "runtime/linker MEASURED_IGNORED or runtime/start C05_EXTRA_IGNORED", flush=True)
                return 2
            fl = int(r.stdout.split("status=")[1].split()[0], 16) if "status=" in r.stdout else 0
            step("%s_%s_enforce_pages_valid" % (name, prog), r.returncode == 0 and "verdict=Valid" in r.stdout, r.stdout[-300:])
            step("%s_%s_csops_valid_adhoc" % (name, prog), fl == 0x2200_0201, hex(fl))  # macOS 27.2.1 `codesign -s -` STATUS
            step("%s_%s_csops_cdhash_eq_independent" % (name, prog), ("cdhash=%s (ok)" % ind[prog]) in r.stdout)
            if r.returncode == 0:
                g = qemu(d, kernel)
                last = g.strip().splitlines()[-1] if g.strip() else ""
                step("%s_%s_exit_37_el0" % (name, prog), last.startswith("C05 K EXIT status=37 via=libSystem") and "el1_traps=0" in last, last)
                step("%s_%s_serial_equals_c05_reference" % (name, prog), g == r_ref and len(g.splitlines()) > 30)
                print("LAST %s %s %s" % (name, prog, last))

        # Negative control: one flipped __text byte, enforce: killed before the first instruction.
        d = os.path.join(out, name, "flipped-enforce")
        print("CASE %s flipped enforce" % name)
        r = k08("flipped", d, name, "enforce")
        step("%s_flipped_enforce_killed" % name, r.returncode == 4 and "K08 KILLED signal=9 namespace=CODESIGNING code=2" in r.stdout
             and not os.path.exists(os.path.join(d, "launch.bin")), r.stdout[-300:])
        step("%s_flipped_enforce_csflags_killed_not_valid" % name, csflags(r, "K08 MAP") & 0x0100_0001 == 0x0100_0000)

        # Warn: runs, CS_VALID cleared. Record: runs, CS_VALID kept.
        for mode, want_valid in [("warn", 0), ("record", 1)]:
            d = os.path.join(out, name, "flipped-" + mode)
            print("CASE %s flipped %s" % (name, mode))
            r = k08("flipped", d, name, mode)
            fl = csflags(r, "K08 MAP")
            step("%s_flipped_%s_tolerated" % (name, mode), r.returncode == 0 and "verdict=Tolerated" in r.stdout and fl & 1 == want_valid, r.stdout[-300:])
            if r.returncode == 0:
                g = qemu(d, kernel)
                last = g.strip().splitlines()[-1] if g.strip() else ""
                # The flipped instruction runs: the transcript must differ from the reference or still exit.
                step("%s_flipped_%s_ran_at_el0" % (name, mode), "C05 K BOOT" in g and ("C05 K EXIT" in g or "FAULT" in g.upper()), last)
                print("LAST %s flipped-%s %s" % (name, mode, last))

        # Unsigned: enforce denies at exec; record runs it.
        d = os.path.join(out, name, "unsigned-enforce")
        r = k08("unsigned", d, name, "enforce")
        step("%s_unsigned_enforce_denied" % name, r.returncode == 5 and "K08 DENIED" in r.stdout
             and not os.path.exists(os.path.join(d, "launch.bin")), r.stdout[-200:])

    print("RESULT %s (%d steps, %d failed)" % ("PASS" if all(ok_all) else "FAIL", len(ok_all), ok_all.count(False)))
    return 0 if all(ok_all) else 1


if __name__ == "__main__":
    sys.exit(main())
