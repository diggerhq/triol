#!/usr/bin/env python3
"""C04 negative controls: plant one bug at a time in a copy of src/libsystem.S and run
tools/run.py against it. Every mutant must make the check fail. Original, Apache-2.0."""
import concurrent.futures
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "src/libsystem.S")

# (name, old text, new text, occurrence index). Each old text must exist.
MUTANTS = [
    ("carry_inverted", "b.cs    Lcerror", "b.cc    Lcerror", 0),
    ("carry_ignored_linux_range", "        svc     #0x80\n        b.cs    Lcerror",
     "        svc     #0x80\n        cmn     x0, #4095\n        b.hs    Lcerror", 0),
    ("no_minus_one", "        mov     x0, #-1\n", "", 0),
    ("errno_negated", "2:      str     w0, [x9]", "2:      neg     w0, w0\n        str     w0, [x9]", 0),
    ("errno_64bit_store", "2:      str     w0, [x9]", "2:      str     x0, [x9]", 0),
    ("errno_not_stored", "2:      str     w0, [x9]", "2:      nop", 0),
    ("svc_imm_zero", "svc     #0x80", "svc     #0", 0),
    ("linux_x8_selector", "        mov     x16, #4", "        mov     x8, #4", 0),
    ("getpid_linux_number", "mov     x16, #20", "mov     x16, #172", 0),
    ("write_wrong_number", "mov     x16, #4", "mov     x16, #3", 0),
    ("cerror_static_only", "Lcerror:\n        mrs     x9, TPIDRRO_EL0", "Lcerror:\n        mov     x9, xzr", 0),
    ("error_static_only", "___error:\n        mrs     x0, TPIDRRO_EL0", "___error:\n        mov     x0, xzr", 0),
    ("errno_wrong_slot", "add     x9, x9, #8", "add     x9, x9, #0", 0),
    ("exit_returns", "brk     #0xc04", "ret", 0),
    ("clobber_x19", "        b.cs    Lcerror\n        ret", "        b.cs    Lcerror\n        mov     x19, #0\n        ret", 0),
    ("use_x18_scratch", "2:      str     w0, [x9]", "2:      mov     x18, x9\n        str     w0, [x18]", 0),
    ("success_clears_errno", "_getpid:\n        mov     x16, #20\n        svc     #0x80\n        b.cs    Lcerror\n        ret",
     "_getpid:\n        mov     x16, #20\n        svc     #0x80\n        b.cs    Lcerror\n        adrp    x9, _tirol_errno_main@PAGE\n        add     x9, x9, _tirol_errno_main@PAGEOFF\n        str     wzr, [x9]\n        ret", 0),
    ("missing_export", "        .globl _getpid\n", "", 0),
    ("extra_export", "        .private_extern _tirol_errno_main\n", "        .globl _tirol_errno_main\n", 0),
    ("host_dependency", "        .globl _write\n_write:\n", "        .globl _write\n_write:\n        b       _host_write\n", 0),
]


def apply(text, old, new, idx):
    pos = -1
    for _ in range(idx + 1):
        pos = text.find(old, pos + 1)
        if pos < 0:
            raise SystemExit("mutant pattern not found: %r" % old)
    return text[:pos] + new + text[pos + len(old):]


def run_one(m):
    name, old, new, idx = m
    with open(SRC) as f:
        text = f.read()
    with tempfile.TemporaryDirectory() as td:
        src = os.path.join(td, "libsystem.S")
        with open(src, "w") as f:
            f.write(apply(text, old, new, idx))
        p = subprocess.run([sys.executable, "-I", os.path.join(HERE, "tools/run.py"), "--lib-src", src,
                            "--out", os.path.join(td, "out"), "--timeout", "15", "--no-pin"],
                           capture_output=True, text=True)
    fails = [l.split(":")[0][5:] for l in p.stdout.splitlines() if l.startswith("FAIL ")]
    if p.returncode != 0 and not fails:
        fails = ["crash: " + (p.stderr.strip().splitlines() or ["?"])[-1][:100]]
    return name, p.returncode != 0, fails


def main():
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as ex:
        res = list(ex.map(run_one, MUTANTS))
    survived = 0
    for name, killed, fails in res:
        if not killed:
            survived += 1
        print("%s %-28s %s" % ("KILLED  " if killed else "SURVIVED", name, ", ".join(fails)))
    print("RESULT %d/%d killed" % (len(res) - survived, len(res)))
    return 1 if survived else 0


if __name__ == "__main__":
    sys.exit(main())
