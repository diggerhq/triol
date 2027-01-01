"""Grade complete serial output. A crash or missing handler never counts as a kill."""
import difflib
from pathlib import Path
import subprocess
import sys

mode, elf = sys.argv[1:]
expected = Path("expected.txt").read_bytes().splitlines(keepends=True)
# The mutant must complete cleanly with precisely the opposite dispatch order.
prefix, raise_request, post, signal, tail = (
    expected[:3], expected[3:6], expected[6:7], expected[7:9], expected[9:]
)
mutated = prefix + signal + raise_request + tail
if mode not in ("normal", "mutant"):
    raise ValueError(mode)

cmd = ["qemu-system-aarch64", "-machine",
       "virt-8.2,gic-version=3,virtualization=off,secure=off",
       "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M",
       "-display", "none", "-monitor", "none", "-serial", "stdio",
       "-nic", "none", "-no-reboot", "-kernel", elf]
for run in range(1, 21 if mode == "normal" else 2):
    output = subprocess.run(cmd, stdout=subprocess.PIPE, timeout=15, check=True).stdout
    lines = output.replace(b"\r\n", b"\n").splitlines(keepends=True)
    if run == 1:
        sys.stdout.buffer.write(output)
    if mode == "mutant" and lines == expected:
        sys.exit("signal-first mutant survived")
    want = expected if mode == "normal" else mutated
    if lines != want:
        sys.stderr.buffer.writelines(difflib.diff_bytes(difflib.unified_diff, want, lines))
        sys.exit(f"{mode} boot {run} diverged")
if mode == "normal":
    print(f"normal: {run} clean boots, expected transcript matched")
else:
    print("mutant: 1 clean boot, signal-first rejected")
