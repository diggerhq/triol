"""Boot signed Darwin clients against X01 and verify the whole framebuffer."""
from pathlib import Path
import os
import json
import socket
import runpy
import subprocess
import sys
import tempfile


def model(mapped, hidpi, second=False):
    # Logical origin (32,24) on a 2x output. Clip the larger window at the right edge.
    fb = bytearray(b"\x36\x2b\x1d\xff" * (800 * 600))
    if mapped:
        for y in range(480 if hidpi else 400):
            for x in range(800 - 64 if hidpi else 640):
                off = 4 * ((48 + y) * 800 + 64 + x)
                r, g = (x % 256, y % 256) if hidpi else ((x // 2) % 256, y // 2)
                if second:
                    r, g, b = 255 - r, 255 - g, 255 - (r ^ g)
                else:
                    b = r ^ g
                fb[off:off+4] = bytes((b, g, r, 255))
    return fb


def frame_hash(mapped, hidpi, second=False):
    fb = model(mapped, hidpi, second)
    h = 0xcbf29ce484222325
    for byte in fb:
        h = ((h ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return f"{h:016x}"


def check_frames(serial, hashes):
    frames = [line for line in serial.splitlines() if line.startswith("C05 FRAME")]
    expected = [f"C05 FRAME surface=1 hash={h}" for h in hashes]
    if frames != expected:
        raise RuntimeError((frames, expected))


def scanout(dest, kernel, mapped, hidpi, hashes):
    """Keep the display alive after PSCI shutdown, then read it via QMP."""
    serial = dest / "ramfb.log"
    ppm = dest / "screen.ppm"
    cmd = ["qemu-system-aarch64", "-accel", "tcg", "-M", "virt", "-cpu", "max",
           "-m", "512", "-display", "none", "-device", "ramfb", "-nic", "none",
           "-S", "-no-shutdown", "-no-reboot", "-monitor", "none", "-qmp", "stdio",
           "-serial", f"file:{serial}", "-kernel", str(kernel)]
    for name, addr in [("launch.bin", run["DESC_PA"]), ("ram.bin", run["RAM_PA"])]:
        cmd += ["-device", f"loader,file={dest/name},addr={addr:#x},force-raw=on"]
    host, guest = socket.socketpair()
    with host, guest, subprocess.Popen(
            cmd, stdin=guest, stdout=guest) as proc:
        try:
            guest.close()
            host.settimeout(10)
            with host.makefile("rb") as events:
                if "QMP" not in json.loads(events.readline()):
                    raise RuntimeError("missing QMP greeting")
                host.sendall(b'{"execute":"qmp_capabilities"}\n')
                if "return" not in json.loads(events.readline()):
                    raise RuntimeError("QMP negotiation failed")
                host.sendall(b'{"execute":"cont"}\n')
                while True:
                    event = json.loads(events.readline())
                    if "error" in event:
                        raise RuntimeError(event)
                    if event.get("event") == "SHUTDOWN":
                        break
                command = {"execute": "screendump", "arguments": {"filename": str(ppm)}, "id": 1}
                host.sendall(json.dumps(command).encode() + b"\n")
                while True:
                    result = json.loads(events.readline())
                    if result.get("id") == 1:
                        if "return" not in result:
                            raise RuntimeError(result)
                        break
        finally:
            proc.kill()
    lines = serial.read_text()
    if "C05 RAMFB ready" not in lines or "C05 K EXIT status=37 via=libSystem" not in lines:
        raise RuntimeError(lines[-1000:])
    check_frames(lines, hashes)
    pixels = model(mapped, hidpi, bool(hashes))
    expected = bytearray(800 * 600 * 3)
    for channel in range(3):
        expected[channel::3] = pixels[2-channel::4]
    if ppm.read_bytes() != b"P6\n800 600\n255\n" + expected:
        raise RuntimeError(f"wrong screen {ppm.read_bytes()[:32]!r}")
    print("PASS ramfb", dest.name, "480000 RGB pixels")


root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("libSystem.B.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
      "-no_fixup_chains"]

with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    subprocess.run(["cargo", "build", "--locked", "--manifest-path",
                    root.parents[1]/"desktop/compositor/Cargo.toml", "--target-dir", out],
                   check=True)
    subprocess.run(["rustc", "--edition", "2021", "--test", root/"harness/display.rs",
                    "--extern", f"tirol_compositor={out}/debug/libtirol_compositor.rlib",
                    "-o", out/"test-adapter"], check=True)
    subprocess.run([out/"test-adapter"], check=True)
    for repeat in (False, True):
        subprocess.run(["sh", root/"harness/build.sh", out], check=True,
                       env=dict(os.environ, C05_DISPLAY="1", C05_REPEAT=str(int(repeat))))
        cases = [(True, False), (True, True)]
        if not repeat:
            cases.extend([(False, False), (False, True)])
        for mapped, hidpi in cases:
            final = frame_hash(mapped, hidpi, repeat)
            want = f"C05 DISPLAY mapped={int(mapped)} hash={final}"
            hashes = [frame_hash(True, hidpi), final] if repeat else []
            probe = out/(("display" if mapped else "uncommitted") + ("-2x" if hidpi else ""))
            if repeat:
                probe = probe.with_name("repeat-" + probe.name)
            obj = probe.with_suffix(".o")
            flags = [] if mapped else ["-DSKIP_COMMIT"]
            if repeat:
                flags.append("-DC05_REPEAT")
            if hidpi:
                flags.append("-DHIDPI")
            wire = probe.with_suffix(".wire.o")
            for source, target in [("display.c", obj), ("xrgb.c", wire)]:
                subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                                "-fno-stack-protector", *flags, "-c", root/"fixtures"/source,
                                "-o", target], check=True)
            subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", probe, obj, wire,
                                 files["libSystem.B.dylib"]], check=True)
            for label, slides in run["SLIDES"].items():
                dest = out/(probe.name + "-" + label)
                images = [(run["MAIN"], str(probe)), (run["LIBSYS"], files["libSystem.B.dylib"])]
                rc, result, err = run["tstart"](str(dest), files, slides, images=images,
                                               extra=["--aliases", "--verify-signatures"])
                if rc:
                    raise RuntimeError((result, err))
                if mapped:
                    serial = run["qemu"](str(dest), files["kernel.elf"], 10)
                    if "C05 K EXIT status=78 via=libSystem" not in serial or "C05 DISPLAY" in serial:
                        raise RuntimeError(("default kernel", label, serial[-1000:]))
                serial = run["qemu"](str(dest), str(out/"kernel.elf"), 10)
                seen = [line for line in serial.splitlines() if line.startswith("C05 DISPLAY")]
                if seen != [want] or "C05 K EXIT status=37 via=libSystem" not in serial:
                    raise RuntimeError((label, want, serial[-1000:]))
                print("PASS signed Wayland", label, want)
                check_frames(serial, hashes)
                if repeat:
                    print("PASS repeat", label, hashes)
                scanout(dest, out/"kernel.elf", mapped, hidpi, hashes)
