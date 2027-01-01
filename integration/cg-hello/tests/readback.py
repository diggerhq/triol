"""Independent full-screen PPM oracle for the X01 host adapter."""
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
from PIL import Image, ImageChops

out = Path(sys.argv[1])

v = json.loads(Path(__file__).parents[1].joinpath("vector.json").read_text())
golden = Image.open(out / "qa/hello-tirol-text/golden.png").convert("RGBA")
if list(golden.size) != v["size"] or golden.getchannel("A").getextrema() != (255, 255):
    sys.exit("expected opaque Q03-2 golden at client resolution")
gray = golden.convert("RGB")
r, g, b = gray.split()
if not (r.tobytes() == g.tobytes() == b.tobytes() and r.getextrema() == (0, 255)):
    sys.exit("expected black-on-white coverage")
white = Image.new("L", gray.size, 255)
blue = Image.merge("RGB", (r, g, white))
red = Image.merge("RGB", (white, g, b))


def expected(image):
    frame = Image.new("RGB", (800, 600), "#1d2b36")
    frame.paste(image, (32, 24))
    return frame


def capture(name, args):
    sock = str(out / "wayland")
    ppm = out / (name + ".ppm")
    server = subprocess.Popen([out / "host/debug/tirol-compositor-host", "--socket", sock, "--scale", "1"],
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
for name, args, target in [("clean", [], gray), ("blue", ["--blue"], blue),
                           ("swap", ["--swap"], blue)]:
    signal.alarm(10)
    frame, maps = capture(name, args)
    signal.alarm(0)
    actual = Image.open(out / (name + ".ppm"))
    if maps != 1 or actual.size != (800, 600) or actual.mode != "RGB":
        sys.exit(f"{name}: unexpected map count or readback geometry")
    delta = ImageChops.difference(actual, expected(target))
    peak = max(hi for lo, hi in delta.getextrema())
    print(name, hashlib.sha256(frame).hexdigest(), "peak", peak)
    if name == "swap":
        if peak <= 16 or actual.tobytes() != expected(red).tobytes():
            sys.exit("swap must fail blue comparison and match reversed channels")
    elif peak != 0:
        sys.exit(f"{name}: expected exact pixels, first difference box {delta.getbbox()}")
