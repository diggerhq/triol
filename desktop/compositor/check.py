#!/usr/bin/env python3
"""X01 readback check: a real libwayland client against the compositor.

For each case it starts `tirol-compositor-host` on a fresh socket, runs the
test client until it reports its last frame callback, asks the compositor for
a readback (PPM, the same format as the QEMU screendump of guest runs), and compares
it with the frame rendered here from vectors/scene.json alone. The checker
does not import or call the compositor: it has its own geometry, blending and
scene model.

  clean     default build              must match the expected frame exactly
  negative  --features drop-damage     must fail the readback, and the only
                                       difference must be the stale rectangle
                                       named in the scene (client and log healthy)

Guest cases (--guest-clean/--guest-negative): the same scene and the same
two verdicts, but the compositor runs inside QEMU virt as a bare-metal Tirol
guest (A01 boot path, V01 ramfb framebuffer) and the readback is QMP
`screendump` of the ramfb display. The client there is the in-memory script
(src/script.rs), as the guest cannot run libwayland yet.

virtio-gpu cases (gpu-clean/gpu-negative-drop-damage, same ELFs): QEMU gets
`virtio-gpu-device` (virtio-mmio) and no ramfb, so the guest scans out
through M01's driver and transfers only its damaged rectangles; the readback
is the screendump of the virtio-gpu scanout.

Usage: check.py --client BIN --clean HOST --negative HOST
                [--guest-clean ELF --guest-negative ELF] --out DIR
Exit 0 when every case pair behaves as required. Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import queue
import re
import socket
import threading
import struct
import subprocess
import sys
import tempfile
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SCENE = os.path.join(HERE, "vectors", "scene.json")
TIMEOUT = 20.0
GUEST_TIMEOUT = 90.0


def hexint(s: str) -> int:
    return int(s, 16)


# ---------------------------------------------------------------- expected frame

def blend(src: int, dst: int) -> int:
    """Premultiplied source-over onto an opaque pixel, 0xRRGGBB result."""
    a = src >> 24
    if a == 255:
        return src & 0xFFFFFF
    out = 0
    for sh in (0, 8, 16):
        s = (src >> sh) & 0xFF
        d = (dst >> sh) & 0xFF
        out |= min(255, s + (d * (255 - a) + 127) // 255) << sh
    return out


def draw(buf: list, w: int, h: int, ops: list) -> None:
    for op in ops:
        if op["op"] == "checker":
            c0, c1 = (hexint(c) for c in op["colors"])
            n = op["cell"]
            for y in range(h):
                for x in range(w):
                    buf[y * w + x] = c1 if (x // n + y // n) % 2 else c0
        elif op["op"] == "fill":
            x0, y0, rw, rh = op["rect"]
            c = hexint(op["color"])
            for y in range(y0, y0 + rh):
                for x in range(x0, x0 + rw):
                    buf[y * w + x] = c
        else:
            raise ValueError(op["op"])


def expected_frame(scene: dict, skip_buffer_damage: bool = False) -> list:
    """Rows of 0xRRGGBB. With skip_buffer_damage, models the negative control."""
    o = scene["output"]
    W, H, S = o["width"], o["height"], o["scale"]
    fb = [hexint(o["background"])] * (W * H)
    cz = scene["cascade"]
    upd = scene["update"]
    for n, win in enumerate(scene["windows"]):
        lw, lh = win["logical"]
        b = win["buffer_scale"]
        bw, bh = lw * b, lh * b
        buf = [0] * (bw * bh)
        draw(buf, bw, bh, win["draw"])
        if upd["window"] == win["name"]:
            ops = [op for op in upd["draw"] if not (skip_buffer_damage and op["damage"] == "buffer")]
            draw(buf, bw, bh, ops)
        opaque = win["format"] == "xrgb8888"
        ox, oy = (cz["x0"] + cz["dx"] * n) * S, (cz["y0"] + cz["dy"] * n) * S
        pw, ph = lw * S, lh * S
        for py in range(max(0, oy), min(H, oy + ph)):
            by = (py - oy) * b // S
            for px in range(max(0, ox), min(W, ox + pw)):
                bx = (px - ox) * b // S
                src = buf[by * bw + bx]
                if opaque:
                    src |= 0xFF000000
                fb[py * W + px] = blend(src, fb[py * W + px])
    return fb


# ---------------------------------------------------------------- images

def read_ppm(path: str) -> tuple:
    data = open(path, "rb").read()
    parts = data.split(maxsplit=4)
    if parts[0] != b"P6" or parts[3] != b"255":
        raise ValueError("not a P6/255 PPM")
    w, h = int(parts[1]), int(parts[2])
    px = parts[4]
    if len(px) != w * h * 3:
        raise ValueError("PPM size mismatch")
    return w, h, [(px[i] << 16) | (px[i + 1] << 8) | px[i + 2] for i in range(0, len(px), 3)]


def write_png(path: str, w: int, h: int, fb: list) -> None:
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for p in fb[y * w:(y + 1) * w]:
            raw += bytes(((p >> 16) & 255, (p >> 8) & 255, p & 255))

    def chunk(t: bytes, d: bytes) -> bytes:
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))

    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")
    open(path, "wb").write(png)


def compare(w: int, h: int, got: list, want: list) -> dict:
    """Counts differing pixels and their bounding box [x, y, w, h]."""
    diff = [i for i in range(w * h) if got[i] != want[i]]
    if not diff:
        return {"diff_pixels": 0, "bbox": None}
    xs = [i % w for i in diff]
    ys = [i // w for i in diff]
    x0, y0 = min(xs), min(ys)
    return {"diff_pixels": len(diff), "bbox": [x0, y0, max(xs) - x0 + 1, max(ys) - y0 + 1],
            "first": [xs[0], ys[0], f"0x{got[diff[0]]:06x}", f"0x{want[diff[0]]:06x}"]}


# ---------------------------------------------------------------- running

class Proc:
    """Child process whose merged stdout is read by a thread into a queue."""

    def __init__(self, argv: list, log: list, tag: str):
        self.p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, text=True, bufsize=1)
        self.log, self.tag = log, tag
        self.q: queue.Queue = queue.Queue()
        self.t = threading.Thread(target=self._pump, daemon=True)
        self.t.start()

    def _pump(self) -> None:
        for line in self.p.stdout:
            self.q.put(line)
        self.q.put(None)

    def wait_line(self, prefix: str, fail: tuple = (), timeout: float = TIMEOUT) -> str:
        end = time.monotonic() + timeout
        while True:
            left = end - time.monotonic()
            if left <= 0:
                break
            try:
                line = self.q.get(timeout=left)
            except queue.Empty:
                break
            if line is None:
                self.q.put(None)
                break
            self.log.append(f"{self.tag}: {line.rstrip()}")
            if line.startswith(prefix):
                return line.strip()
            if fail and line.startswith(fail):
                raise RuntimeError(f"{self.tag}: {line.strip()}")
        raise RuntimeError(f"{self.tag}: no '{prefix}' line (exit {self.p.poll()})")

    def drain(self) -> None:
        try:
            self.p.wait(timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            self.p.kill()
            self.p.wait()
            self.log.append(f"{self.tag}: KILLED after timeout")
        self.t.join(timeout=TIMEOUT)
        while True:
            line = self.q.get_nowait() if not self.q.empty() else None
            if line is None:
                break
            self.log.append(f"{self.tag}: {line.rstrip()}")


def run_case(host: str, client: str, ppm: str, log: list) -> None:
    with tempfile.TemporaryDirectory() as d:
        sock = os.path.join(d, "wayland-x01")
        comp = Proc([host, "--socket", sock], log, "compositor")
        try:
            comp.wait_line("TIROL COMPOSITOR READY")
            cl = Proc([client, sock], log, "client")
            try:
                cl.wait_line("TIROL CLIENT DONE")
                comp.p.stdin.write(f"readback {ppm}\n")
                comp.p.stdin.flush()
                comp.wait_line("READBACK OK")
            finally:
                cl.p.stdin.close()
                cl.drain()
            if cl.p.returncode != 0:
                raise RuntimeError(f"client exit {cl.p.returncode}")
            comp.p.stdin.write("quit\n")
            comp.p.stdin.flush()
        finally:
            comp.p.stdin.close()
            comp.drain()


def qmp(path: str, deadline: float):
    """Connects to QEMU's QMP socket; returns a function that runs one command."""
    while True:
        s = socket.socket(socket.AF_UNIX)
        try:
            s.settimeout(max(0.1, deadline - time.monotonic()))
            s.connect(path)
            break
        except OSError:
            s.close()
            if time.monotonic() > deadline:
                raise RuntimeError("QMP socket never came up")
            time.sleep(0.05)
    f = s.makefile("rwb")

    def recv() -> dict:
        line = f.readline()
        if not line:
            raise RuntimeError("QMP closed")
        return json.loads(line)

    def cmd(name: str, **args) -> dict:
        f.write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        f.flush()
        while True:
            m = recv()
            if "return" in m:
                return m["return"]
            if "error" in m:
                raise RuntimeError(f"QMP {name}: {m['error'].get('desc')}")

    recv()  # greeting
    cmd("qmp_capabilities")
    return cmd


def qemu_argv(elf: str, qmp_path: str, display: str = "ramfb") -> list:
    dev = {"ramfb": ["-device", "ramfb"],
           "virtio-gpu": ["-global", "virtio-mmio.force-legacy=false",
                          "-device", "virtio-gpu-device,xres=800,yres=600"]}[display]
    return [os.environ.get("QEMU", "qemu-system-aarch64"),
            "-machine", "virt-8.2,gic-version=3,virtualization=off,secure=off",
            "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M",
            "-display", "none", "-monitor", "none", "-serial", "stdio",
            "-qmp", f"unix:{qmp_path},server=on,wait=off",
            *dev, "-nic", "none", "-no-reboot", "-kernel", elf]


DISPLAY_LINE = {"ramfb": "TIROL DISPLAY RAMFB 800X600", "virtio-gpu": "TIROL DISPLAY VIRTIO-GPU 800X600"}


def run_guest(elf: str, ppm: str, log: list, display: str = "ramfb") -> None:
    """Boots the guest until it reports done, then screendumps its display."""
    with tempfile.TemporaryDirectory() as d:
        qmp_path = os.path.join(d, "qmp.sock")
        g = Proc(qemu_argv(elf, qmp_path, display), log, "guest")
        try:
            g.p.stdin.close()
            g.wait_line(DISPLAY_LINE[display], fail=("TIROL FAIL", "TIROL PANIC"), timeout=GUEST_TIMEOUT)
            g.wait_line("X01 GUEST DONE", fail=("TIROL FAIL", "TIROL PANIC"), timeout=GUEST_TIMEOUT)
            cmd = qmp(qmp_path, time.monotonic() + TIMEOUT)
            cmd("screendump", filename=ppm)
            try:
                cmd("quit")
            except (RuntimeError, OSError):
                pass
        finally:
            if g.p.poll() is None:
                g.p.terminate()
            g.drain()


def grade(scene: dict, case: str, ppm: str, log: list) -> dict:
    """Pure grading step (unit-tested by test_check.py)."""
    o = scene["output"]
    res = {"case": case}
    bad_log = [l for l in log if "T0 UNSUPPORTED" in l or " ERROR " in l or "FAIL" in l]
    res["log_problems"] = bad_log
    maps = [l for l in log if " MAP surface " in l]
    res["maps"] = len(maps)
    w, h, got = read_ppm(ppm)
    if (w, h) != (o["width"], o["height"]):
        res.update(readback="fail", reason=f"SIZE: readback is {w}x{h}")
        return res
    want = expected_frame(scene)
    res.update(compare(w, h, got, want))
    res["readback"] = "pass" if res["diff_pixels"] == 0 else "fail"
    if res["readback"] == "fail":
        r = res["bbox"]
        res["reason"] = f"READBACK: {res['diff_pixels']} pixels differ in x={r[0]} y={r[1]} {r[2]}x{r[3]}"
    # Does the frame equal the model of the negative control (stale buffer-damage rect)?
    res["matches_stale_model"] = got == expected_frame(scene, skip_buffer_damage=True)
    return res


THREADS_RE = re.compile(r"TIROL THREADS F03 end ProcessExit spawned 2 switches (\d+) client_exit Some\(0\) "
                        r"reaped \d+ released 2 held 0$")


def threads_errors(case: str, log: list) -> list:
    """Guest cases run client and compositor as two F03 threads: the ledger line
    must show a clean process exit, both stacks released and real switching."""
    for line in log:
        m = THREADS_RE.search(line)
        if m:
            return [] if int(m.group(1)) >= 4 else [f"{case}: only {m.group(1)} thread switches"]
    return [f"{case}: no clean F03 thread ledger line"]


def verdict(scene: dict, clean: dict, neg: dict) -> list:
    errors = []
    if clean["readback"] != "pass":
        errors.append(f"clean: {clean.get('reason')}")
    if clean["log_problems"] or clean["maps"] != len(scene["windows"]):
        errors.append(f"clean: log problems {clean['log_problems']} maps {clean['maps']}")
    if neg["readback"] != "fail":
        errors.append("negative: readback passed, the control cannot fail")
    else:
        stale = scene["negative"]["stale_output_rect"]
        # Exactly the modelled stale frame (B's opaque square hides part of the rectangle).
        if neg["bbox"] != stale or not neg["matches_stale_model"]:
            errors.append(f"negative: failed for another reason {neg.get('reason')}, expected stale {stale}")
    if neg["log_problems"] or neg["maps"] != len(scene["windows"]):
        errors.append(f"negative: must fail on the readback alone; log problems {neg['log_problems']}")
    return errors


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--client", required=True)
    ap.add_argument("--clean", required=True)
    ap.add_argument("--negative", required=True)
    ap.add_argument("--guest-clean")
    ap.add_argument("--guest-negative")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    if bool(a.guest_clean) != bool(a.guest_negative):
        ap.error("--guest-clean and --guest-negative go together")
    os.makedirs(a.out, exist_ok=True)
    scene = json.load(open(SCENE))
    o = scene["output"]
    results = {}
    cases = [("clean", a.clean, None), ("negative-drop-damage", a.negative, None)]
    if a.guest_clean:
        cases += [("guest-clean", a.guest_clean, "ramfb"),
                  ("guest-negative-drop-damage", a.guest_negative, "ramfb"),
                  ("gpu-clean", a.guest_clean, "virtio-gpu"),
                  ("gpu-negative-drop-damage", a.guest_negative, "virtio-gpu")]
    for case, binary, guest in cases:
        log: list = []
        ppm = os.path.abspath(os.path.join(a.out, f"readback-{case}.ppm"))
        try:
            if guest:
                run_guest(os.path.abspath(binary), ppm, log, guest)
            else:
                run_case(os.path.abspath(binary), os.path.abspath(a.client), ppm, log)
            results[case] = grade(scene, case, ppm, log)
            if guest:
                results[case]["log"] = [l for l in log if "TIROL THREADS" in l]
            _, _, got = read_ppm(ppm)
            write_png(os.path.join(a.out, f"readback-{case}.png"), o["width"], o["height"], got)
            os.remove(ppm)
        except Exception as e:  # noqa: BLE001 - reported as a failed case
            results[case] = {"case": case, "readback": "error", "reason": str(e), "log_problems": [str(e)], "maps": 0,
                             "bbox": None, "diff_pixels": -1, "matches_stale_model": False}
        open(os.path.join(a.out, f"log-{case}.txt"), "w").write("\n".join(log) + "\n")
        r = results[case]
        print(f"{case}: readback {r['readback']}" + (f" ({r.get('reason')})" if r.get("reason") else ""))
    write_png(os.path.join(a.out, "expected.png"), o["width"], o["height"], expected_frame(scene))
    errors = verdict(scene, results["clean"], results["negative-drop-damage"])
    if a.guest_clean:
        errors += [f"guest {e}" for e in verdict(scene, results["guest-clean"], results["guest-negative-drop-damage"])]
        errors += [f"virtio-gpu {e}" for e in verdict(scene, results["gpu-clean"], results["gpu-negative-drop-damage"])]
        for case in ("guest-clean", "guest-negative-drop-damage", "gpu-clean", "gpu-negative-drop-damage"):
            errors += threads_errors(case, results[case].get("log", []))
    json.dump({"v": 0, "ticket": "X01", "cases": results, "errors": errors, "pass": not errors},
              open(os.path.join(a.out, "results.json"), "w"), indent=1)
    for e in errors:
        print(f"CHECK FAIL: {e}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
