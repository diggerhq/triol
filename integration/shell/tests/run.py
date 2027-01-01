"""Serial driver for the test ELF only. Never execute commands on the host."""
import hashlib
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import time

case = json.loads(Path("session.json").read_bytes())
assert case["v"] == 0 and case["profile"] == "I05-test-double"
prompt = case["prompt"].encode()
end = b"I05 PROBE END\n"
unsupported = b"T0 UNSUPPORTED 1 shell_exec\n"
outputs = {
    "ls -1 work": b"a\r\nb\r\n",
    "cat work/a work/b | grep buffer": b"last-buffer\r\n",
    "cat &": b"[1] stopped cat\r\n",
    "fg": b"resumed\r\nresumed\r\n^D\b\b",
    "echo $?": b"1\r\n",
}
expected = b"".join(prompt + cmd.encode() + b"\r\n" + outputs.get(cmd, b"")
                    for cmd in case["commands"])


def boot(elf, commands, marker):
    argv = ["qemu-system-aarch64", "-M", "virt-8.2", "-cpu", "max",
            "-accel", "tcg", "-smp", "1", "-m", "512M", "-nodefaults",
            "-display", "none", "-monitor", "none", "-serial", "stdio",
            "-nic", "none", "-kernel", elf]
    raw = bytearray()
    events = []
    start = time.monotonic()
    with subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as vm:
        def until(suffix):
            begin = len(raw)
            while len(raw) == begin or not raw.endswith(suffix):
                remaining = start + 10 - time.monotonic()
                if remaining <= 0 or not select.select([vm.stdout], [], [], remaining)[0]:
                    raise TimeoutError(bytes(raw))
                data = os.read(vm.stdout.fileno(), 4096)
                raw.extend(data)
                if not data or len(raw) > 8192 or b"T0 PANIC" in raw:
                    raise RuntimeError(bytes(raw))
                if b"T0 UNSUPPORTED" in raw and marker != unsupported:
                    raise RuntimeError(bytes(raw))
            chunk = bytes(raw[begin:]).removesuffix(marker)
            events.append([round(time.monotonic() - start, 6), "o", chunk.decode()])

        try:
            until(prompt)
            for i, cmd in enumerate(commands):
                keys = cmd + "\n"
                if cmd == "fg":
                    keys += case["foreground_input"]
                vm.stdin.write(keys.encode())
                vm.stdin.flush()
                until(marker if i == len(commands) - 1 else prompt)
        finally:
            vm.kill()
    return bytes(raw).removesuffix(marker), events


def compare(want, got):
    if got != want:
        offset = next((i for i, (a, b) in enumerate(zip(want, got)) if a != b),
                      min(len(want), len(got)))
        raise ValueError(f"byte {offset}: expected {want[offset:offset+24]!r}, "
                         f"got {got[offset:offset+24]!r}")


normal, mutant, *record = sys.argv[1:]
actual, events = boot(normal, case["commands"], end)
compare(expected, actual)
print("QEMU probe matched", len(actual), "bytes", hashlib.sha256(actual).hexdigest())
broken, _ = boot(mutant, case["commands"], end)
try:
    compare(expected, broken)
except ValueError as error:
    compare(expected.replace(b"last-buffer\r\n", b"", 1), broken)
    print("drop-tail rejected at", error)
else:
    raise RuntimeError("drop-tail survived")
prefix, _ = boot(normal, ["/bin/bash"], unsupported)
compare(b"$ /bin/bash\r\n", prefix)
print(unsupported.decode().strip(), "(expected, test dispatcher)")
if record:
    header = {"version": 2, "width": 80, "height": 24,
              "title": "I05 QEMU test double (no Bash or Mac capture)"}
    Path(record[0]).write_text("".join(json.dumps(row) + "\n" for row in [header, *events]))
