#!/usr/bin/env python3
"""M01 QEMU cases. Usage: check.py <guest-elf> --out <dir> [--cases a,b]

Verdicts come from the host: the scanout is read back from QEMU's framebuffer with QMP
`screendump` and compared pixel by pixel with the pattern recomputed here; Venus context
creation and submission are traced and the reply is read with QMP pmemsave. Guest serial lines
are only cross-checked.

Cases:
  mmio-2d  virtio-gpu-device (F09's virtio-mmio transport); 2D blobs need host udmabuf, so no blob
  pci-2d   virtio-gpu-pci
  venus    virtio-gpu-gl-pci, venus=on, blob=on, hostmem=64M, SDL GL under Xvfb when no DISPLAY
"""
import argparse
import json
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

QEMU = os.environ.get("QEMU", "qemu-system-aarch64")
MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2")
W, H = 320, 240


def pattern(x, y):
    """Independent of src/lib.rs `pattern`: returns (R, G, B) as the host framebuffer shows it."""
    return (x & 0xFF, y & 0xFF, ((x * 3) ^ (y * 5)) & 0xFF)


class Fail(Exception):
    pass


def need(cond, msg):
    if not cond:
        raise Fail(msg)


def read_ppm(path):
    with open(path, "rb") as f:
        data = f.read()
    # P6\n<w> <h>\n<max>\n<rgb>
    m = re.match(rb"P6\s+(\d+)\s+(\d+)\s+(\d+)\s", data)
    need(m is not None, f"not a P6 PPM: {data[:20]!r}")
    w, h, mx = (int(v) for v in m.groups())
    need(mx == 255, f"PPM max {mx}")
    px = data[m.end():]
    need(len(px) == w * h * 3, f"PPM length {len(px)} != {w}x{h}x3")
    return w, h, px


def grade_frame(path):
    """Returns (mismatching pixels, first mismatch or None, width, height)."""
    w, h, px = read_ppm(path)
    need((w, h) == (W, H), f"framebuffer is {w}x{h}, want {W}x{H}")
    bad, first = 0, None
    for y in range(h):
        row = y * w * 3
        for x in range(w):
            got = tuple(px[row + 3 * x: row + 3 * x + 3])
            if got != pattern(x, y):
                bad += 1
                if first is None:
                    first = {"x": x, "y": y, "got": list(got), "want": list(pattern(x, y))}
    return bad, first, w, h


class Qmp:
    def __init__(self, path, timeout=30):
        t = time.monotonic() + timeout
        while True:
            try:
                self.s = socket.socket(socket.AF_UNIX)
                self.s.connect(path)
                break
            except OSError:
                self.s.close()
                need(time.monotonic() < t, "QMP socket never came up")
                time.sleep(0.1)
        self.f = self.s.makefile("rwb")
        self._read()  # greeting
        self.cmd("qmp_capabilities")

    def _read(self):
        while True:
            line = self.f.readline()
            need(line, "QMP closed")
            msg = json.loads(line)
            if "event" not in msg:
                return msg

    def cmd(self, name, **args):
        self.f.write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        self.f.flush()
        r = self._read()
        need("error" not in r, f"QMP {name}: {r}")
        return r


def argv_for(case, elf, qmp):
    a = [QEMU, "-machine", f"{MACHINE},gic-version=3,virtualization=off,secure=off,highmem=off",
         "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "256M", "-nodefaults",
         "-nic", "none", "-no-reboot", "-serial", "stdio", "-monitor", "none",
         "-qmp", f"unix:{qmp},server=on,wait=off",
         "-trace", "virtio_gpu_cmd_ctx_create", "-trace", "virtio_gpu_cmd_ctx_destroy",
         "-trace", "virtio_gpu_cmd_res_create_blob", "-trace", "virtio_gpu_cmd_set_scanout",
         "-trace", "virtio_gpu_cmd_ctx_submit", "-D", qmp + ".trace", "-trace", "virtio_gpu_features"]
    if case == "mmio-2d":
        a += ["-display", "none", "-global", "virtio-mmio.force-legacy=false",
              "-device", f"virtio-gpu-device,xres={W},yres={H}"]
    elif case == "pci-2d":
        a += ["-display", "none", "-device", f"virtio-gpu-pci,xres={W},yres={H}"]
    elif case == "venus":
        a += ["-display", "sdl,gl=on",
              "-device", f"virtio-gpu-gl-pci,xres={W},yres={H},venus=on,blob=on,hostmem=64M"]
    else:
        raise Fail(f"unknown case {case}")
    return a + ["-kernel", elf]


def boot(case, elf, work, timeout=240):
    qmp = os.path.join(work, f"{case}.qmp")
    shot = os.path.join(work, f"{case}.ppm")
    argv = argv_for(case, elf, qmp)
    if case == "venus" and not os.environ.get("DISPLAY"):
        xvfb = shutil.which("xvfb-run")
        need(xvfb is not None, "venus case needs DISPLAY or xvfb-run")
        argv = [xvfb, "-a", "-s", "-screen 0 1024x768x24"] + argv
    t0 = time.monotonic()
    # Own process group, so a timeout also kills QEMU and Xvfb under xvfb-run.
    p = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                         stderr=subprocess.PIPE, start_new_session=True)
    lines, err = [], []
    threading.Thread(target=lambda: err.append(p.stderr.read()), daemon=True).start()
    timed_out = threading.Event()

    def kill():
        if p.poll() is None:
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

    def expire():
        timed_out.set()
        kill()
    watchdog = threading.Timer(timeout, expire)
    watchdog.start()
    reply = b""
    ready = False
    try:
        for raw in p.stdout:
            line = raw.decode("latin-1").rstrip("\r\n")
            lines.append(line)
            if line == "M1 READY":
                ready = True
                break
            if line == "M1 OFF" or line.startswith("M1 PANIC"):
                break
        if ready:
            q = Qmp(qmp)
            if case != "venus":  # a GL scanout has no 2D surface for screendump
                q.cmd("screendump", filename=shot)
            else:
                bases = re.findall(r"^M1 HOSTMEM base=(0x[0-9a-f]+) ", "\n".join(lines), re.M)
                if len(bases) == 1:
                    path = os.path.join(work, "reply.bin")
                    q.cmd("pmemsave", val=int(bases[0], 16), size=4096, filename=path)
                    with open(path, "rb") as f:
                        reply = f.read()
            q.cmd("quit")
        p.wait(timeout=30)
    finally:
        watchdog.cancel()
        kill()
        p.wait()
    time.sleep(0.1)
    stderr = b"".join(err).decode("latin-1")
    if os.path.exists(qmp + ".trace"):
        with open(qmp + ".trace") as trace:
            stderr += "\n" + trace.read()
    if timed_out.is_set():
        stderr += f"\n[check.py] killed after {timeout}s without M1 READY\n"
    return {"reply": reply, "lines": lines, "stderr": stderr, "ready": ready, "shot": shot if ready and case != "venus" else None,
            "rc": p.returncode, "argv": argv, "seconds": round(time.monotonic() - t0, 2)}


def serial(r):
    return [l for l in r["lines"] if l.startswith(("M1 ", "T0 "))]


def discovery(page, version, lines):
    def words(offset, count):
        return struct.unpack_from(f"<{count}I", page, offset)

    for end in (88, 164, 2240, 2880, 2308):
        need(words(end, 5) == (137, 0, 1, 0, version), f"missing marker at {end}")
    need(words(64, 6) == (0, 0, 1, 0, 100, 0), "instance creation failed")
    op, result, *devices = words(128, 9)
    need(op == 2 and result in (0, 5) and devices == [1, 0, 1, 1, 0, 101, 0],
         "missing first physical device")
    need(words(192, 3) == (6, 1, 0) and words(224, 2) == (256, 0), "bad properties")
    api, driver, vendor, device, kind = words(204, 5)
    name, nul, _ = page[232:488].partition(b"\0")
    need(name and nul and api >> 22 == 1 and kind <= 4, "bad device identity")
    need(words(2368, 9) == (147, 1, 0, 1000059000, 1, 0, 1000207000, 0, 0),
         "bad timeline feature chain")
    timeline, = words(2404, 1)
    need(timeline <= 1 and f"M1 PHYSICAL api={api:#x} type={kind} timeline={timeline}" in lines,
         "physical device disagrees with guest")
    need(words(2304, 1) == (1,), "missing instance destruction")
    return dict(name=name.decode("utf-8"), api=api, driver=driver, vendor=vendor,
                device=device, type=kind, timeline=bool(timeline))


def queue_signal(page, version, lines):
    def reply(start, length, expected):
        end = start + length
        need(struct.unpack_from("<5I", page, end) == (137, 0, 1, 0, version),
             f"missing queue marker at {end}")
        need(struct.unpack_from(f"<{len(expected)}I", page, start) == expected,
             f"wrong queue reply at {start}")

    reply(2944, 48, (7, 1, 0, 1, 1, 0))
    flags, count = struct.unpack_from("<II", page, 2968)
    need(flags & 1 and count, "no graphics queue")
    reply(3024, 24, (11, 0, 1, 0, 102, 0))
    reply(3072, 20, (155, 1, 0, 103, 0))
    reply(3120, 24, (40, 0, 1, 0, 104, 0))
    reply(3168, 24, (172, 0, 1, 0, 0, 0))
    reply(3216, 8, (18, 0))
    for slot in range(15):
        start = 3360 + 48 * slot
        reply(start, 24, (172, 0, 1, 0))
        value, = struct.unpack_from("<Q", page, start + 16)
        if value:
            break
    need(value == 7, "wrong timeline counter")
    need("M1 GRAPHICS queue=0 timeline=0->7" in lines, "missing guest confirmation")
    reply(3296, 4, (41,))
    reply(3328, 4, (12,))
    return dict(family=0, flags=flags, count=count, initial=0, final=value, reads=slot + 1)


def check_case(case, r):
    s = serial(r)
    need(s and s[0] == "M1 BOOT", f"no boot line; stderr: {r['stderr'][-600:]}")
    need(not any(l.startswith(("M1 FAIL", "M1 PANIC")) for l in s), f"guest failed: {s[-3:]}")
    need(r["ready"], f"guest never reached READY: {s[-3:]}; stderr: {r['stderr'][-600:]}")
    transport = "mmio" if case == "mmio-2d" else "pci"
    need(any(l.startswith(f"M1 TRANSPORT {transport}") for l in s), f"wrong transport: {s[:3]}")
    info = {}
    # The host framebuffer is the judge, before anything the guest says about itself.
    if case != "venus":
        bad, first, _, _ = grade_frame(r["shot"])
        need(bad == 0, f"readback: {bad} of {W * H} pixels differ, first {first}")
        info["readback"] = {"pixels": W * H, "mismatched": 0}
    need(f"M1 SCANOUT 0 res=1 {W}x{H} stride={W * 4}" in s, "scanout line missing or wrong stride")
    # The bogus capset is the host-side negative for context creation.
    if case == "venus":
        need("M1 CTX 2 bogus refused-locally" in s, "driver sent a context for an unadvertised capset")
        # Observation only: QEMU does not report virglrenderer's refusal back to the guest.
        info["host_on_unknown_capset"] = next(
            (l.split()[-1] for l in s if l.startswith("M1 CTX 2 bogus host=")), "not-tried")
        need(any(re.match(r"M1 BLOB 10 guest task=1 va=0x[0-9a-f]+ size=65536 rw=1$", l) for l in s),
             "guest blob not mapped into the task")
        need(re.search(r"virtio_gpu_cmd_res_create_blob res 0xa, size 65536", r["stderr"]),
             "QEMU trace has no create_blob for res 10")
        need("M1 CTX 1 attach 10 OK" in s, "blob not attached to the Venus context")
        need(any(re.match(r"M1 CAPSET id=4 ", l) for l in s), "host does not advertise Venus")
        need("M1 CTX 1 venus OK" in s and "M1 CTX 1 destroy OK" in s, "Venus context lines")
        need(any(l.startswith("M1 HOSTMEM ") for l in s), "no hostmem region on gl-pci")
        tr = re.findall(r"virtio_gpu_cmd_ctx_create ctx 0x1, name (\S+)", r["stderr"])
        need(tr == ["tirol-m01-venus"], f"QEMU trace of ctx 1: {tr}")
        need(re.search(r"virtio_gpu_cmd_ctx_destroy ctx 0x1", r["stderr"]), "no destroy trace")
        need("virtio_gpu_cmd_res_create_blob res 0xb, size 4096" in r["stderr"], "missing reply blob")
        need("virtio_gpu_cmd_ctx_submit ctx 0x1, size 52" in r["stderr"], "missing Venus submission")
        need(len(r["reply"]) == 4096, "missing QMP reply")
        op, result, present, version = struct.unpack_from("<IIQI", r["reply"])
        need((op, result, present) == (137, 0, 1) and version >> 22 == 1, "invalid Vulkan reply")
        base = next(l.split()[2][5:] for l in s if l.startswith("M1 HOSTMEM base="))
        need(f"M1 REPLY pa={base} version={version:#x}" in s, "guest and QMP disagree")
        info["instance_version"] = f"1.{(version >> 12) & 1023}.{version & 4095}"
        info["physical_device"] = discovery(r["reply"], version, s)
        physical = info["physical_device"]
        need(physical["api"] >= 0x402000 and physical["timeline"], "timeline feature unavailable")
        info["queue"] = queue_signal(r["reply"], version, s)
        # Independent control. Keep the version and command traces intact but
        # remove the returned physical device handle from the QMP capture.
        mutant = bytearray(r["reply"])
        mutant[156:164] = bytes(8)
        try:
            discovery(mutant, version, s)
        except Fail as exc:
            need(str(exc) == "missing first physical device", "wrong discovery control failure")
        else:
            raise Fail("zero physical device handle accepted")
        info["venus_trace"] = tr
    else:
        need("T0 UNSUPPORTED virtio-gpu.venus" in s, "2D device must report Venus unsupported")
        need("T0 UNSUPPORTED virtio-gpu.resource-blob" in s, "2D device must report blobs unsupported")
    need("T0 UNSUPPORTED virtio-gpu.cross-domain" in s, "cross-domain must trap as T0 UNSUPPORTED")
    return info


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("elf")
    ap.add_argument("--out", required=True)
    ap.add_argument("--cases", default=os.environ.get("M1_CASES", "mmio-2d,pci-2d,venus"))
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    results, failed = [], False
    with tempfile.TemporaryDirectory(prefix="m01-") as work:
        for case in a.cases.split(","):
            r = boot(case, a.elf, work)
            with open(os.path.join(a.out, f"serial-{case}.txt"), "w") as f:
                f.write("\n".join(r["lines"]) + "\n")
            with open(os.path.join(a.out, f"qemu-trace-{case}.txt"), "w") as f:
                f.write("\n".join(l for l in r["stderr"].splitlines()
                                  if "virtio_gpu" in l or "qemu" in l.lower()) + "\n")
            if r["shot"]:
                shutil.copy(r["shot"], os.path.join(a.out, f"readback-{case}.ppm"))
            res = {"case": case, "seconds": r["seconds"], "argv": r["argv"][r["argv"].index(QEMU) + 1:]}
            try:
                res.update(check_case(case, r))
                res["verdict"] = "pass"
                print(f"PASS {case} ({r['seconds']}s)")
            except Fail as e:
                res["verdict"] = "fail"
                res["why"] = str(e)
                failed = True
                print(f"FAIL {case}: {e}")
            results.append(res)
    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump({"v": 0, "ticket": "M01", "results": results}, f, indent=1)
        f.write("\n")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
