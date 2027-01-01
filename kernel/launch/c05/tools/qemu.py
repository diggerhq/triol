#!/usr/bin/env python3
"""B07 QEMU evidence: C05's dynamic program launched through B07 at EL0.

For each slide set, boots C05's EL1 test harness twice with identical addresses:
  ref  descriptor from C05's own tstart (frame from C05's launch),
  b07  descriptor from examples/qemu_c05.rs (frame from the B07 task after its checks).
Both serial transcripts must be byte-identical and end in exit 37 via libSystem with no
EL1 trap. Refusals (bad sp, bad pc) must print REFUSED and write no descriptor.
Needs ../../../runtime/start (C05) and ../../tasks (B05). Prints PASS/FAIL lines and RESULT.
"""
import os, shutil, subprocess, sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
START = os.path.normpath(os.path.join(HERE, "..", "..", "..", "runtime", "start"))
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
        s = (e.stdout or b"").decode("ascii", "replace") + "B07 HOST TIMEOUT\n"
    s = s.replace("\r\n", "\n")
    s = s[s.find("C05 K BOOT"):] if "C05 K BOOT" in s else s
    open(os.path.join(d, "serial.txt"), "w").write(s)
    return s


def main():
    out = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "out"))
    shutil.rmtree(out, ignore_errors=True)
    b = os.path.join(out, "build")
    os.makedirs(b)
    for s in ["fixtures/build.sh", "guest/build.sh", "harness/build.sh"]:
        sh(["sh", os.path.join(START, s), b])
    sh(["cargo", "build", "--locked", "-q", "--bin", "tstart"], cwd=START)
    sh(["cargo", "build", "--locked", "-q", "--example", "qemu_c05"], cwd=HERE)
    tstart = os.path.join(START, "target", "debug", "tstart")
    ex = os.path.join(HERE, "target", "debug", "examples", "qemu_c05")
    kernel = os.path.join(b, "kernel.elf")
    for n in ["c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf"]:
        print("SHA256 %s %s" % (n, sh(["sha256sum", os.path.join(b, n)]).split()[0]))

    for name, s in SETS.items():
        ref, b07 = os.path.join(out, name, "ref"), os.path.join(out, name, "b07")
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
        print(sh([ex, b, b07, name]).strip())
        r, g = qemu(ref, kernel), qemu(b07, kernel)
        last = g.strip().splitlines()[-1] if g.strip() else ""
        step("%s_b07_exit_37_el0" % name, last.startswith("C05 K EXIT status=37 via=libSystem") and "el1_traps=0" in last, last)
        step("%s_b07_equals_c05_reference" % name, r == g and len(g.splitlines()) > 30,
             "ref %d lines, b07 %d lines" % (len(r.splitlines()), len(g.splitlines())))
        print("LAST %s %s" % (name, last))

    for bad in ["bad-sp", "bad-pc"]:
        d = os.path.join(out, "neg_" + bad)
        p = subprocess.run([ex, b, d, "s1", bad], capture_output=True, text=True)
        step("neg_%s_refused_before_entry" % bad, p.returncode == 3 and p.stdout.startswith("REFUSED")
             and not os.path.exists(os.path.join(d, "launch.bin")), (p.stdout + p.stderr).strip()[-200:])
        print("NEG %s %s" % (bad, p.stdout.strip()))

    print("RESULT %s (%d steps, %d failed)" % ("PASS" if all(ok_all) else "FAIL", len(ok_all), ok_all.count(False)))
    return 0 if all(ok_all) else 1


if __name__ == "__main__":
    sys.exit(main())
