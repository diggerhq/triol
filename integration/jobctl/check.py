"""Reboot stock C05 for each row. Never derive guest status from host status."""
from pathlib import Path
import re
import shutil
import subprocess
import sys

EXIT = re.compile(r"C05 K EXIT status=(\d+) via=libSystem pc=0x[0-9a-f]+ "
                  r"el0_traps=([1-9]\d*) el1_traps=0 done")
KEYS = "abcdefghijklmnopqrstuvwZBP"


def verify(serial, expected, selector, count=3):
    lines = serial.splitlines()
    if any(line.startswith("T0 UNSUPPORTED") for line in lines):
        raise ValueError("unsupported trap in C05 transcript")
    if (len(lines) != 3 or lines[0] != "C05 K BOOT" or
            not re.fullmatch(r"C05 K ENTER pages=[1-9]\d* fp=on", lines[1])):
        raise ValueError(serial)
    match = EXIT.fullmatch(lines[2])
    if not match:
        raise ValueError(serial)
    status, traps = map(int, match.groups())
    if expected == "wrong result (ENOSYS)" and (status, traps) == (178, count):
        return
    if expected == "pass" and status == 0 and selector == 20 and traps == 2:
        return
    raise ValueError(f"{expected} contradicted by {serial}")


def diagnostic(d):
    # A second kernel logs x16 and x1 at the original ENOSYS branch only.
    harness = d / "runtime/start/harness"
    shutil.copytree("../../runtime/start/harness", harness)
    (d / "kernel").mkdir()
    (d / "kernel/fpsimd").symlink_to(Path("../../kernel/fpsimd").resolve())
    src = harness / "kernel.c"
    old = "f[0] = 78; /* ENOSYS */"
    if src.read_text().count(old) != 1:
        raise ValueError("review C05 dispatch")
    trace = r'puts_("MISS "); putdec(nr); puts_(" "); putdec(nr == 7 ? f[2] : f[1]); puts_("\n");'
    src.write_text(src.read_text().replace(old, trace + old))
    (d / "diag").mkdir()
    subprocess.run(["sh", harness / "build.sh", d / "diag"], check=True)


def boot(d, key, kernel="kernel.elf"):
    args = ["debug/tstart", "--main", "/bin/probe", "--out", "run",
            "--image", "/bin/probe=probe", "--slide", "/bin/probe=0x100000000",
            "--image", "/usr/lib/libSystem.B.dylib=libSystem.B.dylib",
            "--slide", "/usr/lib/libSystem.B.dylib=0x200000000",
            "--interp", "/usr/lib/dyld=dyld", "--arg", "probe", "--arg", key]
    subprocess.run(args, cwd=d, check=True, stdout=subprocess.DEVNULL)
    qemu = ["qemu-system-aarch64", "-M", "virt-8.2", "-accel", "tcg", "-cpu", "max",
            "-m", "512", "-smp", "1", "-nographic", "-monitor", "none", "-serial",
            "stdio", "-nic", "none", "-no-reboot", "-kernel", kernel,
            "-device", "loader,file=run/launch.bin,addr=0x47ff0000,force-raw=on",
            "-device", "loader,file=run/ram.bin,addr=0x48000000,force-raw=on"]
    return subprocess.run(qemu, cwd=d, check=True, timeout=10, text=True,
                          stdout=subprocess.PIPE).stdout


def routing(d):
    name = "ctrl_c_goes_to_the_foreground_job_only"
    for crate in ("tty", "vfs"):
        shutil.copytree(Path("../../kernel") / crate, d / crate,
                        ignore=shutil.ignore_patterns("target", "build"))
    cmd = ["cargo", "test", "--offline", "--locked", "--test", "jobs"]
    subprocess.run(cmd, cwd=d / "tty", check=True)
    src = d / "tty/src/dev.rs"
    old = "if let Some(s) = t.ld.input(b, now) {\n            if let Some(pg) = t.pgrp {"
    code = src.read_text()
    if code.count(old) != 1:
        raise ValueError("K14 mutation site changed")
    src.write_text(code.replace(old, old.replace("t.pgrp", "t.session")))
    mutant = subprocess.run(cmd + [name, "--", "--exact"], cwd=d / "tty",
                            stdout=subprocess.PIPE, text=True)
    print(mutant.stdout)
    if (mutant.returncode != 101 or f"test {name} ... FAILED" not in mutant.stdout or
            "SIGINT to the job's group" not in mutant.stdout):
        raise ValueError("wrong-group mutant survived or failed for another reason")


def main(d):
    rows = [list(map(str.strip, line.strip("|").split("|")))
            for line in Path("gaps.md").read_text().splitlines()[4:]
            if re.match(r"^\| [a-zA-Z] \|", line)]
    if "".join(row[0] for row in rows) != KEYS:
        raise ValueError("missing, duplicate or reordered probe")
    diagnostic(d)
    good = boot(d, "0")
    verify(good, "pass", 20)
    print("getpid", good.strip(), flush=True)
    for key, name, nr, owner, expected in rows:
        serial = boot(d, key)
        print(key, name, serial.strip(), flush=True)
        verify(serial, expected, int(nr), 2 if key in "ZBP" else 3)
        diag = boot(d, key, "diag/kernel.elf")
        arg = dict(zip("ghijkl", [20, 18, 21, 22, 19, 2]))
        arg.update(m=3, n=17, o=3, p=17, d=0x80047476, e=0x40047477, f=0x80047476, t=2)
        match = re.search(r"^MISS (\d+) (\d+)\n", diag, re.M)
        if (not match or match[1] != nr or
                (key in arg and int(match[2]) != arg[key]) or
                diag.replace(match[0], "", 1) != serial):
            raise ValueError(diag)
        print(match[0].strip())
    for bad, nr in [(serial, 42), (good.replace("C05 K EXIT", "T0 UNSUPPORTED 1 bsd_20\nC05 K EXIT"), 20)]:
        try:
            verify(bad, "pass", nr)
        except ValueError:
            continue
        raise ValueError("false pass accepted")
    print("Rejected ENOSYS and injected unsupported with successful exit", flush=True)
    routing(d)
    print("Verified 26 gaps, getpid control and negative controls")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
