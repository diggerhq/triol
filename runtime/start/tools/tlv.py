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
    (mutant / "objc").symlink_to(root.parent / "objc")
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

# Model ld64's final empty edge for a prefix export in a synthetic bootstrap
# provider. Keep the child offsets unchanged by leaving one byte of padding.
subprocess.run(["clang", "--target=arm64-apple-macos14", "-x", "assembler", "-c",
                "-", "-o", pair / "prefix.o"], input=b".globl _probeAA, _probeBB\n_probeAA: ret\n_probeBB: ret\n", check=True)
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-no_function_starts", "-no_data_in_code_info"]
main = pair / "signed"
subprocess.run(ld + ["-adhoc_codesign", "-no_fixup_chains", "-pagezero_size", "0x4000",
                     "-o", main, pair / "main.o", files["libc05fix.dylib"],
                     files["libSystem.B.dylib"]], check=True)
provider = pair / "extended"
objects = [pair / (n + ".o") for n in
           "libsystem protector stdio udivti3 abort file strings tlv tlv_thunk prefix".split()]
subprocess.run(ld + ["-no_adhoc_codesign", "-dylib", "-install_name", runner["LIBSYS"],
                     "-o", provider, *objects], check=True)
data = bytearray(provider.read_bytes())
# Match the two siblings and their variable-length ULEB offsets.
siblings, = re.finditer(rb"\x00\x02AA\x00[\x80-\xff]*[\x00-\x7f](BB)\x00[\x80-\xff]*[\x00-\x7f]", data)
data[siblings.start(1):siblings.end()] = data[siblings.end(1):siblings.end()] + bytes(2)
provider.write_bytes(data)
for label, slides in runner["SLIDES"].items():
    dest = pair / ("extended-" + label)
    inputs = {**files, "c05prog": str(main), "libSystem.B.dylib": str(provider)}
    rc, info, err = runner["tstart"](str(dest), inputs, slides, extra=["--aliases", "--verify-signatures"])
    if rc:
        sys.exit(f"FAIL extended TLV {info} {err}")
    serial = runner["qemu"](str(dest), str(build / "kernel.elf"), 10)
    if "C05 K EXIT status=37 via=libSystem" not in serial:
        sys.exit(f"FAIL extended TLV {serial}")
    print("PASS extended TLV provider", label)

# A registrar re-exported from elsewhere must never run. Trap if called.
foreign = "/usr/lib/libforeign.dylib"
subprocess.run(["clang", "--target=arm64-apple-macos14", "-x", "assembler", "-c",
                "-", "-o", pair / "foreign.o"], check=True,
               input=b".globl _tirol_tlv_register\n_tirol_tlv_register: brk #42\n")
subprocess.run(ld + ["-adhoc_codesign", "-dylib", "-install_name", foreign,
                     "-o", pair / "foreign", pair / "foreign.o"], check=True)
subprocess.run(ld + ["-adhoc_codesign", "-dylib", "-install_name", runner["LIBSYS"],
                     "-unexported_symbol", "_tirol_tlv_register", "-reexport_library",
                     pair / "foreign", "-o", provider, *objects], check=True)
images = [(runner["MAIN"], str(main)), (runner["LIBSYS"], str(provider)),
          (runner["FIX"], files["libc05fix.dylib"]), (foreign, str(pair / "foreign"))]
dest = pair / "reject-foreign"
rc, info, err = runner["tstart"](str(dest), files, slide, images=images,
    extra=["--aliases", "--verify-signatures", "--slide", f"{foreign}={slide['fix']+0x100000:#x}"])
if rc:
    sys.exit(f"FAIL foreign TLV {info} {err}")
serial = runner["qemu"](str(dest), str(build / "kernel.elf"), 10)
if serial.splitlines()[-1:] != ["T0 UNSUPPORTED 1 tlv_unregistered_image"]:
    sys.exit(f"FAIL foreign TLV {serial}")
print("PASS foreign TLV registrar refused")
