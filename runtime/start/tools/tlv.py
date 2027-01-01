"""C05 TLV regression. Reuse the existing launcher, slides and TCG kernel."""
import runpy
import shutil
import struct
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
subprocess.run(["cc", "tests/tlv_host.c", "-o", pair / "host"], check=True)
files = {n: str(pair / n) for n in ("c05prog", "libSystem.B.dylib", "libc05fix.dylib")}
for name, path in files.items():
    print("SHA256 TLV", name, runner["sha"](path))
files.update(tstart=str(root / "target/debug/tstart"), dyld=str(build / "dyld"))


def launch(name, **changes):
    d = pair / name
    rc, info, err = runner["tstart"](str(d), dict(files, **changes), slide)
    if rc:
        sys.exit(f"FAIL {name}: {info} {err}")
    serial = runner["qemu"](str(d), str(build / "kernel.elf"), 10)
    return d, serial.splitlines()


def symbols(name, base):
    lines = runner["sh"](["llvm-nm", "--defined-only", files[name]]).splitlines()
    return {line.split()[2]: base + int(line.split()[0], 16)
            for line in lines if len(line.split()) == 3}


def host(d):
    # Read the guest page using the launch descriptor's VA -> PA mapping.
    data = (d / "launch.bin").read_bytes()
    words = struct.unpack("<%dQ" % (len(data) // 8), data)
    pages = dict(zip(words[16::3], words[17::3]))
    offset = pages[words[3]] - words[12]
    page = (d / "ram.bin").read_bytes()[offset:offset + 16384]
    provider = symbols("libSystem.B.dylib", slide["libsys"])
    args = [pair / "host", hex(provider["_tirol_tlv_register"])]
    for image, key in [("libc05fix.dylib", "fix"), ("c05prog", "exe")]:
        syms = symbols(image, slide[key])
        args.extend([hex(syms["_initialized$tlv$init"]), hex(syms["_initialized"])])
    subprocess.run(args, input=page, check=True)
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
