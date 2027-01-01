"""K08 preflight and staged code comparison with real linker signatures."""
from pathlib import Path
import struct
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
      "-no_fixup_chains"]
with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    main = out / "c05prog"
    lib = out / "libc05fix.dylib"
    subprocess.run(ld + ["-dylib", "-install_name", run["FIX"], "-compatibility_version", "1.0.0",
                         "-current_version", "1.0.0", "-o", lib, build / "fix.o",
                         files["libSystem.B.dylib"]], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", main, build / "prog_s.o",
                         build / "prog.o", files["libSystem.B.dylib"], lib], check=True)
    signed = dict(files, c05prog=str(main))
    signed[lib.name] = str(lib)
    opts = ["--aliases", "--verify-signatures"]
    for label, slides in run["SLIDES"].items():
        dest = out / label
        rc, result, err = run["tstart"](str(dest), signed, slides, extra=opts)
        if rc or not result["k08_main_slots"] or not result["k08_main_text_bytes"]:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        print("PASS verified main and dylib", label)
    def reject(name, inputs, flags, detail):
        dest = out / name
        rc, result, err = run["tstart"](str(dest), inputs, slides, extra=flags)
        if rc != 1 or detail not in result.get("detail", "") or (dest / "launch.bin").exists():
            raise RuntimeError((name, result, err))
        print("PASS refused", name)
    reject("default", signed, [], "UnsupportedCommand")
    reject("aliases", signed, ["--aliases"], "UnsupportedCommand")
    reject("unsigned", files, opts, "signature command")
    for path in (main, lib):
        bad = out / ("bad-" + path.name)
        data = bytearray(path.read_bytes())
        data[0x1000] ^= 1
        bad.write_bytes(data)
        reject("tampered-" + path.name, {**signed, path.name: str(bad)}, opts, "signature preflight denied")

    # Add opaque split-segment metadata to our own unsigned fixture, then
    # generate an ad hoc signature covering both the command and its payload.
    sign = runpy.run_path(str(root.parents[1] / "integration/signatures/fixtures.py"))["signature"]
    unsigned = out / "padded.dylib"
    subprocess.run([flag if flag != "-adhoc_codesign" else "-no_adhoc_codesign" for flag in ld]
                   + ["-headerpad", "0x100", "-dylib", "-install_name", run["FIX"],
                      "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
                      "-o", unsigned, build / "fix.o", files["libSystem.B.dylib"]], check=True)
    subprocess.run([sys.executable, "-I", root / "tools/round_linkedit.py", unsigned], check=True)
    raw = bytearray(unsigned.read_bytes())
    count, size = struct.unpack_from("<II", raw, 16)
    cursor = 32
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", raw, cursor)
        if cmd == 0x19:
            segment = raw[cursor+8:cursor+24].rstrip(b"\0")
            if segment == b"__LINKEDIT":
                link = cursor
            if segment == b"__TEXT":
                text_size, = struct.unpack_from("<Q", raw, cursor+48)
                first, = struct.unpack_from("<I", raw, cursor+120)
        cursor += length
    if cursor != 32 + size or first < cursor + 48 or any(raw[cursor:cursor+48]):
        raise RuntimeError("insufficient fixture padding")
    raw.extend(bytes(-len(raw) % 16))
    start = len(raw)
    raw.extend(bytes(16))
    stop = len(raw)
    def split(name, offset, length, width=16, copies=1):
        data = raw.copy()
        record = struct.pack("<4I", 0x1e, width, offset, length)[:width].ljust(width, b"\0")
        n = len(sign(data, text_size))
        commands = copies * record + struct.pack("<4I", 0x1d, 16, stop, n)
        struct.pack_into("<II", data, 16, count + copies + 1, size + len(commands))
        data[cursor:cursor+len(commands)] = commands
        fileoff, = struct.unpack_from("<Q", data, link+40)
        struct.pack_into("<Q", data, link+48, stop + n - fileoff)
        path = out / (name + ".dylib")
        path.write_bytes(data + sign(data, text_size))
        return {**signed, lib.name: str(path)}
    for label, slides in run["SLIDES"].items():
        dest = out / ("split-" + label)
        rc, result, err = run["tstart"](str(dest), split(label, start, 16), slides, extra=opts)
        if rc:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        print("PASS signed split metadata", label)
    for name, fields in [("short", (start, 16, 8)), ("long", (start, 16, 24)),
                         ("duplicate", (start, 16, 16, 2)), ("text", (0, 16)),
                         ("overflow", (0xffffffff, 2)), ("signature", (start, 17)),
                         ("past-end", (stop, 0x10000))]:
        reject(name, split(name, *fields), opts, "invalid metadata")
    unsigned_data = raw.copy()
    struct.pack_into("<II", unsigned_data, 16, count + 1, size + 16)
    struct.pack_into("<4I", unsigned_data, cursor, 0x1e, 16, start, 16)
    fileoff, = struct.unpack_from("<Q", raw, link+40)
    struct.pack_into("<Q", unsigned_data, link+48, stop - fileoff)
    unsigned.write_bytes(unsigned_data)
    reject("unsigned-split", {**signed, lib.name: str(unsigned)}, opts, "UnsupportedCommand")
    tampered = split("payload", start, 16)
    payload = Path(tampered[lib.name])
    data = bytearray(payload.read_bytes())
    data[start] ^= 1
    payload.write_bytes(data)
    reject("tampered-split", tampered, opts, "signature preflight denied")
