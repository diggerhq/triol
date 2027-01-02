"""Signed C05 launcher guest. Supply C05 run.py output and kernel directories."""
import json
import os
import selectors
import time
from pathlib import Path
import runpy
import socket
import struct
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
root = here.parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
cpu = sys.argv[1:2] == ["--cpu"]
if cpu:
    base, absent, live = map(lambda s: Path(s).resolve(), sys.argv[2:])
else:
    base, child, absent, live = map(lambda s: Path(s).resolve(), sys.argv[1:])
files = {n: str(base / "build" / n) for n in ("libSystem.B.dylib", "dyld")}
files["tstart"] = os.environ.get("TSTART", str(root / "target/debug/tstart"))


def boot(dest, kernel, capture):
    cmd = ["qemu-system-aarch64", "-accel", "tcg", "-M", "virt", "-cpu", "max",
           "-m", "672" if cpu else "512", "-display", "none", "-device", "ramfb", "-nic", "none",
           "-no-reboot", "-monitor", "none", "-serial", "stdio", "-kernel", str(kernel)]
    for name, addr in [("launch.bin", 0x47f00000 if cpu else run["DESC_PA"]), ("ram.bin", run["RAM_PA"])]:
        cmd += ["-device", f"loader,file={dest/name},addr={addr:#x},force-raw=on"]
    # QMP over an inherited socket avoids any socket discovery race.
    host, guest = socket.socketpair()
    cmd += ["-chardev", f"socket,id=qmp,fd={guest.fileno()}", "-mon", "chardev=qmp,mode=control"]
    with host, guest, subprocess.Popen(cmd, pass_fds=[guest.fileno()], stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE) as proc:
        guest.close()
        host.settimeout(10)
        q = host.makefile("rb")
        def command(name, **args):
            host.sendall(json.dumps(dict(execute=name, arguments=args)).encode() + b"\n")
            while True:
                msg = json.loads(q.readline())
                if "error" in msg:
                    raise RuntimeError(msg)
                if "return" in msg:
                    return
        try:
            assert "QMP" in json.loads(q.readline())
            command("qmp_capabilities")
            frames = []
            if capture:
                deadline = time.monotonic() + 15
                data = b""
                with selectors.DefaultSelector() as sel:
                    sel.register(proc.stdout, selectors.EVENT_READ)
                    for i in range(5):
                        while b"FRAME" not in data:
                            if not sel.select(deadline - time.monotonic()):
                                raise RuntimeError(("timeout", data[-500:]))
                            chunk = os.read(proc.stdout.fileno(), 8192)
                            if not chunk:
                                raise RuntimeError(data[-500:])
                            data += chunk
                        data = data.split(b"FRAME", 1)[1]
                        ppm = dest / f"{i}.ppm"
                        command("screendump", filename=str(ppm))
                        frames.append(ppm.read_bytes().split(b"\n",3)[3])
                        proc.stdin.write(b"c")
                        proc.stdin.flush()
                assert frames[0] == frames[2] == frames[4]
                assert frames[1] == frames[3]
                def rgb(i,x,y):
                    off = 3*(800*y+x)
                    return frames[i][off:off+3].hex()
                assert rgb(0,1,40) == "1c2733" and rgb(1,1,40) == "1d2b36"
                assert rgb(0,20,60) == "5fb3a1"
                assert rgb(0,84,68) == rgb(1,84,68) == "0a0a00"
            return proc.communicate(timeout=12)[0].decode()
        finally:
            if proc.poll() is None:
                proc.kill()


def capacity(out, slides, probe, flags):
    # Grow zero-fill away from the executable's demand arena and high stack.
    # Re-sign the fixture library for every size. Calibrate with one page
    # because section alignment may consume part of the first page.
    lib = out/"padded.dylib"
    images = [(run["MAIN"], str(probe)), (run["LIBSYS"], str(lib))]
    def stage(pages, case):
        asm = f".zerofill __DATA,__bss,Lpad,{pages * 16384},3\n"
        subprocess.run(["clang", "--target=arm64-apple-macos14", "-x", "assembler",
                        "-c", "-", "-o", out/"pad.o"], input=asm, text=True, check=True)
        subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                        "-adhoc_codesign", "-no_uuid", "-fixup_chains", "-dylib", "-install_name",
                        run["LIBSYS"], "-compatibility_version", "1", "-current_version", "1",
                        "-o", lib, base/"build/libsystem.o", out/"pad.o"], check=True)
        dest = out/case
        rc, info, err = run["tstart"](str(dest), files, slides, images=images, extra=flags)
        if case == "over":
            if rc != 1 or dest.exists() or "OutOfMemory" not in info.get("detail", ""):
                raise RuntimeError((case, rc, info, err))
        elif rc:
            raise RuntimeError((case, info, err))
        return info.get("pages")

    extra = 34816 - stage(1, "initial")
    if stage(extra + 1, "full") != 34816:
        raise RuntimeError("CPU frame count")
    stage(extra + 2, "over")
    full = out/"full"
    data = (full/"launch.bin").read_bytes()
    h = struct.unpack_from("<16Q", data)
    if (len(data) != 835712 or h[5:7] != (34816, 6) or h[12:14] != (0x48000000, 544 << 20)
            or h[15] & 0x20000001 != 0x20000001 or (full/"ram.bin").stat().st_size != h[13]):
        raise RuntimeError("CPU launch descriptor")
    return full


def check(out, capture):
    objects = []
    for source in ("probe", "display", "xrgb", "core_dock"):
        obj = out / (source + ".o")
        flags = ["-Dmain=draw"] if source == "display" else []
        if capture and source == "probe":
            flags.append("-DLIVE")
        directory = here if source in ("probe", "core_dock") else root/"fixtures"
        subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                        "-fno-stack-protector", *flags, "-c", directory/(source+".c"),
                        "-o", obj], check=True)
        objects.append(obj)
    probe = out / "probe"
    build = root.parents[1]/"frameworks/ApplicationServices/guest/build.sh"
    def exports(enabled):
        folder = out / ("on" if enabled else "off")
        subprocess.run(["sh",build,folder], env=dict(os.environ, C05_LAUNCHER=str(enabled)),check=True)
        image = folder / "ApplicationServices"
        return set(subprocess.check_output(["llvm-nm","-gjU",image],text=True).split())
    base_symbols, launcher_symbols = exports(0), exports(1)
    assert base_symbols <= launcher_symbols
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
          "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
          "-no_fixup_chains", "-pagezero_size", "0x4000", "-o", probe]
    lib = files["libSystem.B.dylib"]
    omit = subprocess.run(ld + ["-fixup_chains"] + objects[:-1] + [out/"off/ApplicationServices",lib], capture_output=True, text=True)
    missing = {line.split("undefined symbol: ")[1] for line in omit.stderr.splitlines()
               if "undefined symbol: " in line}
    assert omit.returncode and missing == {"_CoreDockGetOrientationAndPinning",
        "_CoreDockGetAutoHideEnabled", "_CoreDockSetAutoHideEnabled"}, omit.stderr
    assert launcher_symbols - base_symbols == missing
    subprocess.run(ld + ["-fixup_chains"] + objects[:-1] + [out/"on/ApplicationServices",lib],check=True)
    # C05 fixture libSystem has no CoreFoundation. Run the same provider
    # source in the signed client after the separate umbrella link check.
    subprocess.run(ld + objects + [lib], check=True)
    flags = ["--aliases", "--verify-signatures"]
    if cpu:
        flags += ["--large-store", "--cpu-frames"]
    for label, slides in run["SLIDES"].items():
        dest = out / label
        images = [(run["MAIN"], str(probe)), (run["LIBSYS"], lib)]
        rc, result, err = run["tstart"](str(dest), files, slides, images=images,
                                        extra=flags)
        if rc:
            raise RuntimeError((result, err))
        if cpu:
            if (dest/"ram.bin").stat().st_size != 544 << 20:
                raise RuntimeError("CPU frame file")
            disabled = run["qemu"](str(dest), str(live/"kernel.elf"), 15, cpu_frames=True)
            if "C05 K EXIT status=79 via=libSystem" not in disabled:
                raise RuntimeError(("missing ramfb", disabled[-500:]))
            serial = boot(dest, absent/"kernel.elf", False)
            if "C05 K EXIT status=78 via=libSystem" not in serial:
                raise RuntimeError(("missing service", serial[-500:]))
            print("PASS absent ramfb and service", label, 79, 78)
            dest = capacity(dest, slides, probe, flags)
            print("PASS CPU frames 34816, refused 34817", label)
        if not capture:
            disabled = run["qemu"](str(dest), str(child/"kernel.elf"), 12)
            if "C05 K EXIT status=79 via=libSystem" not in disabled:
                raise RuntimeError(("missing ramfb", disabled[-500:]))
            print("PASS absent ramfb", label, 79)
        for folder, status in ([(live,37)] if capture else [(absent,78),(child,37)]):
            serial = boot(dest, folder/"kernel.elf", capture)
            if (f"C05 K EXIT status={status} via=libSystem" not in serial or
                "el1_traps=0 done" not in serial or "C05 DISPLAY mapped=1" not in serial):
                raise RuntimeError((label, serial[-1200:]))
            print("PASS", folder, label, status, flush=True)


for mode in ((True,) if cpu else (False, True)):
    with tempfile.TemporaryDirectory() as temp:
        check(Path(temp), mode)
