"""C05 TLV regression. Reuse the existing launcher, slides and TCG kernel."""
import runpy
import re
import shutil
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
runner = runpy.run_path(str(root / "tools/run.py"))
out = Path(sys.argv[1]).resolve()
build = out / "build"
pair = out / "tlv"
slide = runner["SLIDES"]["s1"]
subprocess.run(["sh", "fixtures/tlv.sh", pair], check=True)
files = {n: str(pair / n) for n in ("c05prog", "libSystem.B.dylib", "libc05fix.dylib")}
for name, path in files.items():
    print("SHA256 TLV", name, runner["sha"](path))
files.update(tstart=str(root / "target/debug/tstart"), dyld=str(build / "dyld"))


def launch(name, **changes):
    d = pair / name
    rc, info, err = runner["tstart"](str(d), dict(files, **changes), slide)
    if rc:
        sys.exit(f"FAIL {name}: {info} {err}")
    serial = runner["qemu"](str(d), str(build / "kernel.elf"), 10, pcs if name == "initializer_reads_tlv" else ())
    return d, serial.splitlines()


def symbols(name, base):
    lines = runner["sh"](["llvm-nm", "--defined-only", files[name]]).splitlines()
    return {line.split()[2]: base + int(line.split()[0], 16)
            for line in lines if len(line.split()) == 3}


# Observe actual EL0 calls at function entry, including the six AArch64 arguments.
reg = symbols("libSystem.B.dylib", slide["libsys"])["_tirol_tlv_register"]
images = [symbols(name, slide[key]) for name, key in
          [("libc05fix.dylib", "fix"), ("c05prog", "exe")]]
ctors = [image["_initializer_reads_tlv"] for image in images]
pcs = [reg, *ctors]


def host(d):
    calls = []
    for block in (d / "calls.log").read_text().split("PC=")[1:]:
        pc = int(block.split()[0], 16)
        args = [int(x, 16) for x in re.findall(r"X0[0-5]=([0-9a-fA-F]+)", block)]
        calls.append((pc, args if pc == reg else []))
    expected = [(reg, [im["_initialized$tlv$init"], 4, 8, 2, im["_initialized"], 2])
                for im in images] + [(ctor, []) for ctor in ctors]
    if calls != expected:
        sys.exit(f"FAIL host_registration_before_first_initializer: {calls} != {expected}")
    print("PASS host_registration_before_first_initializer")


d, lines = launch("initializer_reads_tlv")
host(d)
if len(lines) != 3 or not lines[-1].startswith("C05 K EXIT status=37 via=libSystem "):
    sys.exit(f"FAIL initializer_reads_tlv: {lines}")
print("PASS initializer_reads_tlv and main_reads_tlv")


def unsupported(name, **changes):
    _, lines = launch(name, **changes)
    if len(lines) != 3 or lines[-1] != "T0 UNSUPPORTED 1 tlv_unregistered_image":
        sys.exit(f"FAIL {name}: {lines}")
    print("PASS", name, lines[-1])


unsupported("missing_registration_export", **{"libSystem.B.dylib": str(pair / "no-register.dylib")})
# Mutate only temporary copies. Both must fail on the very first descriptor access.
for mode in ("late", "removed"):
    mutant = pair / mode
    guest = mutant / "start/guest"
    shutil.copytree(root / "guest", guest)
    (mutant / "tlv").symlink_to(root.parent / "tlv")
    (guest.parent / "tools").symlink_to(root / "tools")
    source = guest / "start.c"
    text = source.read_text()
    call, = [line for line in text.splitlines(True) if "if (flags & FLAG_TLV)" in line]
    text = text.replace(call, "")
    if mode == "late":
        end = text.index("\n}", text.index("static void initialize("))
        text = text[:end] + "\n" + call.rstrip() + text[end:]
    source.write_text(text)
    subprocess.run(["sh", guest / "build.sh", mutant], check=True)
    unsupported("initializer_reads_tlv_" + mode, dyld=str(mutant / "dyld"))
