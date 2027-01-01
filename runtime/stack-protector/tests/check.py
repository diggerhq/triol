"""Inspect actual C05 mappings independently of the planner, then boot them."""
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


def launch(slides, program, mode):
    exe = out / program
    rc, info, err = c05.tstart(str(out), files, slides,
                               images=[(c05.MAIN, str(exe)), (c05.LIBSYS, str(lib)), (c05.FIX, str(out / "libc05fix.dylib"))],
                               interp=[(c05.DYLD, str(files["dyld"]))],
                               args=[c05.MAIN, mode])
    if rc:
        raise RuntimeError((info, err))
    return info


def bind(slides, program):
    desc = out / "launch.bin"
    raw = desc.read_bytes()
    words = struct.unpack(f"<{len(raw)//8}Q", raw)
    pages = {va: (pa - c05.RAM_PA, perm)
             for va, pa, perm in struct.iter_unpack("<QQQ", raw[128:])}
    ram = (out / "ram.bin").read_bytes()

    def read(va, access):
        base, perm = pages[va & ~0x3fff]
        assert perm == access and va % 8 == 0
        return struct.unpack_from("<Q", ram, base + (va & 0x3fff))[0]

    nm = c05.sh(["llvm-nm", "-g", str(lib)])
    got = c05.sh(["llvm-objdump", "--macho", "--indirect-symbols", str(out / program)])
    got = got.split("(__DATA_CONST,__got)")[1].split("Indirect symbols")[0]
    targets = {}
    for name, kind in [("___stack_chk_guard", "D"), ("___stack_chk_fail", "T")]:
        offset, = re.findall(rf"^([0-9a-f]+) {kind} {name}$", nm, re.M)
        addr, = re.findall(rf"^(0x[0-9a-f]+)\s+\d+ {name}$", got, re.M)
        target = slides["libsys"] + int(offset, 16)
        assert read(slides["exe"] + int(addr, 16), 3) == target
        targets[kind] = target
    assert read(targets["D"], 3) == 0
    assert pages[targets["T"] & ~0x3fff][1] == 5
    assert words[14:16] == (0, 0)
    return targets


def run(slides, program, mode, expected):
    info = launch(slides, program, mode)
    targets = bind(slides, program)
    # Test-only descriptor extension in C05's two unused words.
    with (out / "launch.bin").open("r+b") as f:
        f.seek(14 * 8)
        f.write(struct.pack("<QQ", targets["D"], mode == "absent"))
    serial = c05.qemu(str(out), str(out / "test.elf"), 8)
    lines = serial.splitlines()
    assert lines[:2] == ["C05 K BOOT", f"C05 K ENTER pages={info['pages']} fp=on"], serial
    if expected == "unsupported":
        assert lines[2:] == ["T0 UNSUPPORTED k10 entropy_source"], serial
        return
    sample = re.fullmatch(r"SEEDED (0x[0-9a-f]+)", lines[2])
    assert sample and sample[1] not in seen, "missing or repeated guard sample"
    seen.add(sample[1])
    markers = ["READY"]
    if mode == "x":
        markers.append("DAMAGED")
    if expected == "terminate":
        # Third instruction in ___stack_chk_fail is the exit SVC.
        status, pc = 127, targets["T"] + 8
    else:
        assert expected == "return"
        markers.append("POST")
        status, pc = 37, int(info["exit_pc"], 16) + 4
    exit_line = (f"C05 K EXIT status={status} via=libSystem pc={pc:#x} "
                 f"el0_traps={len(markers)+1} el1_traps=0 done")
    assert lines[3:] == markers + [exit_line], serial


seen = set()
for name, slides in c05.SLIDES.items():
    for case in json.loads(Path("vectors.json").read_text())["cases"]:
        run(slides, *case)
        print("PASS", name, *case)
assert len(seen) == 6
print("PASS six distinct guard samples")
