"""Public C05 launches with an independent Mach-O and stream oracle."""
import importlib.util
import json
import re
import struct
from pathlib import Path

spec = importlib.util.spec_from_file_location("c05", "../start/tools/run.py")
c05 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c05)
out = Path("build").resolve()
lib = out / "libSystem.B.dylib"
files = {"tstart": "../start/target/debug/tstart", "dyld": out / "dyld"}
nm = c05.sh(["llvm-nm", str(lib)])
got = c05.sh(["llvm-objdump", "--macho", "--indirect-symbols", str(out / "caller")])
got = got.split("(__DATA_CONST,__got)")[1].split("Indirect symbols")[0]


def prepare(slides, args, mode):
    rc, info, err = c05.tstart(str(out), files, slides, args=args,
        images=[(c05.MAIN, str(out / "caller")), (c05.LIBSYS, str(lib)),
                (c05.FIX, str(out / "libc05fix.dylib"))],
        interp=[(c05.DYLD, str(files["dyld"]))])
    if rc:
        raise RuntimeError((info, err))
    desc = out / "launch.bin"
    raw = bytearray(desc.read_bytes())
    pages = {va: (pa - c05.RAM_PA, perm)
             for va, pa, perm in struct.iter_unpack("<QQQ", raw[128:])}
    ram = (out / "ram.bin").read_bytes()

    def read(va, fmt="<Q"):
        base, perm = pages[va & ~0x3fff]
        assert perm == 3 and va % struct.calcsize(fmt) == 0
        return struct.unpack_from(fmt, ram, base + (va & 0x3fff))[0]

    def symbol(name, kind):
        offset, = re.findall(rf"^([0-9a-f]+) {kind} {name}$", nm, re.M)
        return slides["libsys"] + int(offset, 16)

    def binding(name, kind):
        slot, = re.findall(rf"^(0x[0-9a-f]+)\s+\d+ {name}$", got, re.M)
        target = symbol(name, kind)
        assert read(slides["exe"] + int(slot, 16)) == target, name
        return target

    for name, obj, fd in [("___stdoutp", "_out", 1), ("___stderrp", "_err", 2)]:
        address = read(binding(name, "D"))
        assert address == symbol(obj, "d") and read(address, "<I") == fd
    for name in ("_printf", "_fprintf", "_fputs", "_fwrite", "_putchar", "_fflush",
                 "___stack_chk_fail"):
        assert pages[binding(name, "T") & ~0x3fff][1] == 5
    guard = binding("___stack_chk_guard", "D")
    assert read(guard) == 0
    # C04-2 test extension plus high bits of test-only flags for write controls.
    assert raw[112:128] == bytes(16) and raw[49] == 0
    struct.pack_into("<Q", raw, 112, guard)
    raw[49] = mode
    desc.write_bytes(raw)
    return info


def run(slides, args, mode, expected):
    info = prepare(slides, args, mode)
    serial = c05.qemu(str(out), str(out / "test.elf"), 12)
    lines = serial.splitlines()
    assert lines[:2] == ["C05 K BOOT", f"C05 K ENTER pages={info['pages']} fp=on"], serial[:400]
    assert re.fullmatch(r"SEEDED 0x[0-9a-f]+", lines[2])
    if expected == (None, None):
        assert lines[3:] == ["T0 UNSUPPORTED 1 svc_49219"], lines[-2:]
        return
    pc = int(info["exit_pc"], 16) + 4
    assert re.fullmatch(rf"C05 K EXIT status=0 via=libSystem pc={pc:#x} el0_traps=\d+ el1_traps=0 done",
                        lines[-1]), lines[-3:]
    records = lines[3:-1]
    grade(records, expected)
    if any(expected):
        swapped = [("ERR" if r.startswith("OUT ") else "OUT") + r[3:] for r in records]
        reject(swapped, expected)
        reject(records[:-1] + [records[-1][:-2]], expected)


def grade(records, expected):
    streams = {"OUT": bytearray(), "ERR": bytearray()}
    for record in records:
        tag, data = record.split(" ", 1)
        streams[tag].extend(bytes.fromhex(data))
    actual = tuple(bytes(streams[k]) for k in ("OUT", "ERR"))
    if actual != expected:
        raise AssertionError([(len(a), len(e), a[:40], e[:40]) for a, e in zip(actual, expected)])


def reject(records, expected):
    try:
        grade(records, expected)
    except AssertionError:
        return
    raise AssertionError("stream mutation survived")


vectors = json.loads(Path("vectors.json").read_text())
for layout, slides in c05.SLIDES.items():
    for case in vectors["references"]:
        ref = json.loads(Path(f"../../fixtures/native/expected/{case}.json").read_text())
        assert ref["capture"]["kind"] == "native-reference"
        run(slides, ref["input"]["argv"], 0,
            tuple(bytes.fromhex(ref["outcome"][k]) for k in ("stdout_hex", "stderr_hex")))
        print("PASS", layout, case)
    for case, mode, stdout, stderr in vectors["synthetic"]:
        run(slides, ["probe", case], mode,
            tuple(None if h is None else bytes.fromhex(h) for h in (stdout, stderr)))
        print("PASS", layout, case)
