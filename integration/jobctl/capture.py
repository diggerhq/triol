"""Coordinator-only PTY reference capture. Redirect stdout to a fresh private file."""
import hashlib
import json
import os
from pathlib import Path
import platform
import pty
import signal
import subprocess
import tempfile


def exercise(binary, key):
    pid, master = pty.fork()
    if not pid:
        os.execv(binary, [str(binary), key])
    data = bytearray()
    signal.alarm(10)
    try:
        if key != "P":
            marker, reply = (b"READY", b"\x1a") if key == "Z" else (b"INPUT", b"x\n")
            while marker not in data:
                chunk = os.read(master, 256)
                if not chunk or len(data) > 4096:
                    raise ValueError(data)
                data.extend(chunk)
            os.write(master, reply)
        status = os.waitpid(pid, 0)[1]
        print(json.dumps(dict(v=0, case=key, tty=data.hex(), status=status)), flush=True)
        if status:
            raise RuntimeError(key)
    finally:
        signal.alarm(0)
        os.close(master)


def timeout(*_):
    raise TimeoutError("PTY scenario stalled")


if __name__ == "__main__":
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        raise SystemExit("requires an authorized arm64 Mac")
    signal.signal(signal.SIGALRM, timeout)
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / "probe"
        cmd = ["cc", "-std=c11", "-D_DARWIN_C_SOURCE", "-DREFERENCE", "-O1",
               "-Wall", "-Wextra", "-Werror", "-o", str(exe), "probe.c"]
        subprocess.run(cmd, check=True)
        print(json.dumps(dict(v=0, host=platform.platform(), cmd=cmd,
                              sha256=hashlib.sha256(exe.read_bytes()).hexdigest())))
        for case in "ZBP":
            exercise(exe, case)
