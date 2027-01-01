"""Independent full-screen PPM oracle for the X01 host adapter."""
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys

out = Path(sys.argv[1])
v = json.loads(Path(__file__).with_name("vector.json").read_text())


def expected(stride):
    width, height = v["output"]
    w, h = v["size"]
    left, top = v["origin"]
    scale = v["scale"]
    frame = bytearray.fromhex(v["background"]) * (width * height)
    if stride:
        for y in range(h):
            row = bytearray()
            for x in range(w):
                # Reinterpret the tightly packed sequence with the advertised pitch.
                sy, sx = divmod(y * (stride // 4) + x, w)
                rgb = bytes([sx % 256, sy, (sx ^ sy) % 256]) if sy < h else bytes(3)
                row.extend(rgb * scale)
            for dy in range(scale):
                start = ((top + y * scale + dy) * width + left) * 3
                frame[start:start + len(row)] = row
    return f"P6\n{width} {height}\n255\n".encode() + frame


def capture(name, args):
    sock = str(out / "wayland")
    ppm = out / (name + ".ppm")
    server = subprocess.Popen([out / "host/debug/tirol-compositor-host", "--socket", sock],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    client = None
    try:
        log = server.stdout.readline()
        if not log.startswith("TIROL COMPOSITOR READY "):
            raise RuntimeError(log)
        client = subprocess.Popen([out / "hello", *args], stdout=subprocess.PIPE,
                                  env=dict(os.environ, WAYLAND_DISPLAY=sock, XDG_RUNTIME_DIR=str(out)))
        if client.stdout.readline() != b"sync\n":
            raise RuntimeError(f"{name}: no client sync, status {client.poll()}")
        print("readback", ppm, file=server.stdin, flush=True)
        for line in server.stdout:
            log += line
            if line == f"READBACK OK {ppm}\n":
                break
        else:
            raise RuntimeError(log)
        (out / (name + ".log")).write_text(log)
        if "UNSUPPORTED" in log or "ERROR" in log or client.poll() is not None:
            raise RuntimeError(log)
        print("quit", file=server.stdin, flush=True)
        server.stdin.close()
        if server.wait(timeout=3) or client.wait(timeout=3) != 8:
            raise RuntimeError("expected X01 shutdown and client disconnect")
        return ppm.read_bytes(), log.count(" MAP surface ")
    finally:
        for process in (client, server):
            if process and process.poll() is None:
                process.kill()
                process.wait()


def timeout(*_):
    raise TimeoutError("X01 readback")


signal.signal(signal.SIGALRM, timeout)
normal, wrong = v["strides"]
reference = expected(normal)
for name, args, stride in [("clean", [], normal), ("skip", ["--skip-commit"], None),
                           ("stride", ["--wrong-stride"], wrong)]:
    signal.alarm(10)
    frame, maps = capture(name, args)
    signal.alarm(0)
    equal = frame == reference
    print(name, hashlib.sha256(frame).hexdigest(), "maps", maps, "matches", equal)
    if maps != int(bool(stride)) or equal != (name == "clean") or frame != expected(stride):
        sys.exit(f"{name}: unexpected readback or map count")
