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
got = c05.sh(["llvm-objdump", "--macho", "--indirect-symbols", str(out / "caller")])
got = got.split("(__DATA_CONST,__got)")[1].split("Indirect symbols")[0]


c05.ENV = []


def launch(slides, args, provider):
    return c05.tstart(str(out), files, slides, args=args,
        images=[(c05.MAIN, str(out / "caller")), (c05.LIBSYS, str(provider)),
                (c05.FIX, str(out / "libc05fix.dylib"))],
        interp=[(c05.DYLD, str(files["dyld"]))])


def prepare(slides, args, provider):
    nm = c05.sh(["llvm-nm", str(provider)])
    rc, info, err = launch(slides, args, provider)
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

    assert pages[binding("___udivti3", "T") & ~0x3fff][1] == 5
    guard = binding("___stack_chk_guard", "D")
    assert read(guard) == 0 and raw[112:128] == bytes(16)
    struct.pack_into("<Q", raw, 112, guard)
    desc.write_bytes(raw)
    return info


def run(slides, args, provider=lib):
    info = prepare(slides, args, provider)
    serial = c05.qemu(str(out), str(out / "test.elf"), 12)
    lines = serial.splitlines()
    assert lines[:2] == ["C05 K BOOT", f"C05 K ENTER pages={info['pages']} fp=on"], serial
    assert re.fullmatch(r"SEEDED 0x[0-9a-f]+", lines[2])
    pc = int(info["exit_pc"], 16) + 4
    match = re.fullmatch(
        rf"C05 K EXIT status=(\d+) via=libSystem pc={pc:#x} el0_traps=\d+ el1_traps=0 done",
        lines[-1])
    assert match, serial
    streams = {"OUT": bytearray(), "ERR": bytearray()}
    for record in lines[3:-1]:
        tag, data = record.split(" ", 1)
        streams[tag].extend(bytes.fromhex(data))
    return int(match[1]), bytes(streams["OUT"]), bytes(streams["ERR"])


def oracle(args):
    a, b = args[2:]
    if any(not x.isdecimal() or int(x) >= 1 << 128 for x in (a, b)):
        return 65, b"", b"divide: bad operand\n"
    if not int(b):
        return 66, b"", b"divide: division by zero\n"
    q, r = divmod(int(a), int(b))
    return 0, f"q {q} r {r}\n".encode(), b""


def grade(args, actual):
    assert actual == oracle(args), (args, actual, oracle(args))


obj = str(out / "udivti3.o")
for path in (obj, str(lib)):
    assert not c05.sh(["llvm-nm", "-u", path]).strip()
asm = c05.sh(["llvm-objdump", "-d", obj])
assert not re.search(r"\b(?:bl|blr|br|b)\s", asm), asm

vectors = json.loads(Path("vectors.json").read_text())
for layout, slides in c05.SLIDES.items():
    for case in vectors["references"]:
        ref = json.loads(Path(f"../../fixtures/native/expected/{case}.json").read_text())
        args = ref["input"]["argv"]
        expected = ref["outcome"]
        actual = run(slides, args)
        grade(args, actual)
        assert actual == (expected["exit"], bytes.fromhex(expected["stdout_hex"]),
                          bytes.fromhex(expected["stderr_hex"]))
        if expected["exit"] == 66:
            grade(args, run(slides, args, out / "trap.dylib"))
        print("PASS", layout, case)
    for pair in vectors["operands"]:
        args = ["probe", "divide", *pair]
        grade(args, run(slides, args))

    args = ["probe", "divide", "1", "1"]
    rc, info, err = launch(slides, args, out / "without.dylib")
    assert rc and info["reason"] == "unresolved_symbol", (info, err)
    assert "___udivti3 in " + c05.LIBSYS in info["detail"], info
    corrupt = run(slides, args, out / "flip.dylib")
    assert corrupt[1].startswith(f"q {(1 << 127) + 1} r ".encode()), corrupt
    try:
        grade(args, corrupt)
    except AssertionError:
        print("PASS", layout, "boundary cases, missing export, high bit rejected")
    else:
        raise AssertionError("corrupt quotient accepted")
