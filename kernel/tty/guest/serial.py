"""Scripted K14 session. No echo stripping or line-ending normalization."""
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import pty
import re
import select
import signal
import contextlib
import subprocess
import sys
import time

ref = Path(__file__).with_name("reference.json")
cases = json.loads(ref.read_bytes())


def session(name, rx, tx, guest=True, mutant=False):
    deadline = time.monotonic() + 15
    data = bytearray()

    def receive():
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([rx], [], [], remaining)[0]:
            raise TimeoutError(bytes(data))
        try:
            chunk = os.read(rx, 4096)
        except OSError as exc:
            if guest or exc.errno != errno.EIO:
                raise
            chunk = b""
        data.extend(chunk)
        if len(data) > 16384:
            raise ValueError("serial overflow")
        return bool(chunk)

    def require(ok):
        if not ok:
            raise ValueError(bytes(data))

    expected = b""
    if guest:
        while data.count(b"\n") < 2:
            require(receive())
        header = re.match(rb"C05 K BOOT\nC05 K ENTER pages=[1-9]\d* fp=on\n", data)
        require(header)
        expected = header.group()
    for output, keys in cases[name]:
        if not keys:
            break
        expected += output.encode()
        while len(data) < len(expected):
            require(receive())
        if data != expected:
            while receive():
                pass
            raise ValueError(bytes(data))
        payload = bytes.fromhex(keys)
        require(os.write(tx, payload) == len(payload))
    while receive():
        pass
    print(name, "mutant" if mutant else "normal", repr(bytes(data)), flush=True)
    success = expected + output.encode()
    trailer = rb"C05 K EXIT status=0 via=libSystem pc=0x[0-9a-f]+ el0_traps=[1-9]\d* el1_traps=0 done\n"
    matched = data.startswith(success) and re.fullmatch(trailer if guest else b"", data[len(success):])
    if mutant:
        require(not matched and data == expected + b"^CC05 K PANIC SIGINT shell\n")
    else:
        require(matched)


def boot(b, name, kernel):
    cmd = ["qemu-system-aarch64", "-M", "virt-8.2", "-accel", "tcg", "-cpu", "max",
           "-m", "512", "-smp", "1", "-display", "none", "-monitor", "none",
           "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", b / (kernel + ".elf")]
    for file, addr in [("launch.bin", "0x47ff0000"), ("ram.bin", "0x48000000")]:
        cmd += ["-device", f"loader,file={b}/{name}.launch/{file},addr={addr},force-raw=on"]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            session(name, proc.stdout.fileno(), proc.stdin.fileno(), mutant=kernel == "mutant")
            if proc.wait(timeout=2):
                raise RuntimeError("QEMU failed")
        finally:
            if proc.poll() is None:
                proc.kill()


def capture(b, name):
    pid, fd = pty.fork()
    if not pid:
        os.execv(b / name, [name])
    try:
        session(name, fd, fd, guest=False)
        signal.alarm(3)
        try:
            _, status = os.waitpid(pid, 0)
        finally:
            signal.alarm(0)
    except BaseException:
        with contextlib.suppress(ProcessLookupError):
            os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
        raise
    finally:
        os.close(fd)
    if status != 0:
        raise RuntimeError(f"{name}: wait status {status}")


if __name__ == "__main__":
    directory = Path(sys.argv[1])
    mac = sys.argv[2:] == ["--mac"]
    if mac and (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        raise SystemExit("requires native arm64 macOS")
    for path in [ref, directory / "raw", directory / "job"]:
        print(path.name, hashlib.sha256(path.read_bytes()).hexdigest(), flush=True)
    if not mac:
        for file in ("good.elf", "mutant.elf", "dyld", "libSystem.B.dylib"):
            print(file, hashlib.sha256((directory / file).read_bytes()).hexdigest())
    if mac:
        def timeout(*_):
            raise TimeoutError("probe did not exit")
        signal.signal(signal.SIGALRM, timeout)
        for case in ("raw", "job"):
            capture(directory, case)
    else:
        for case in ("raw", "job"):
            boot(directory, case, "good")
        boot(directory, "job", "mutant")
