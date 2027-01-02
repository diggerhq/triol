"""A12-1-1 loader controls built with the project's A12 Mach-O writer."""
import runpy
import struct
import sys
import subprocess
import tempfile
from pathlib import Path

gen = runpy.run_path(str(Path(__file__).resolve().parents[2] / "plan/fixtures/gen.py"))
provider = "/usr/lib/libSystem.B.dylib"
with tempfile.TemporaryDirectory() as tmp:
    script = Path(__file__).resolve().parents[2] / "libsystem/build-protected.sh"
    subprocess.run(["sh", script, tmp], check=True)
    system = (Path(tmp) / "libSystem.B.dylib").read_bytes()
for chained in (False, True):
    images = {
        "tplan": gen["exe"](chained=chained),
        "libtplan.dylib": gen["lib"](
            chained=chained, deps=[(gen["LC_LOAD_DYLIB"], provider)],
            tlv=dict(offsets=[8, 32], data=struct.pack("<QQ", 0x1000, 12345), bss=32),
            rebases_data=[(0x180, 0x1000)],
            binds=[("tlv", i, 1, "__tlv_bootstrap", False, 0) for i in range(2)],
        ),
        "libSystem.B.dylib": system,
    }
    # Poison file padding covered by S_THREAD_LOCAL_ZEROFILL.
    payload = bytearray(images["libtplan.dylib"])
    payload[0x4290:0x42b0] = b"\xaa" * 32
    images["libtplan.dylib"] = payload
    cases = {"chained" if chained else "opcodes": images}
    if not chained:
        for name, section, field, fmt, value in [
            ("escaped", b"__thread_vars", 32, "<Q", 0x100000000),
            ("tlv_variable_pointers", b"__thread_vars", 64, "<I", 0x14),
            ("tlv_init_functions", b"__thread_vars", 64, "<I", 0x15),
            ("tlv_alignment", b"__thread_data", 52, "<I", 13),
        ]:
            data = bytearray(images["libtplan.dylib"])
            struct.pack_into(fmt, data, data.index(section) + field, value)
            cases[name] = dict(images, **{"libtplan.dylib": data})
        cases["tlv_export"] = dict(images, **{"libtplan.dylib": gen["lib"](
            exports=dict(gen["LIB_EXPORTS"], _tp_add=(1, 0x1000)))})
    for case, files in cases.items():
        out = Path(sys.argv[1]) / case
        out.mkdir(parents=True, exist_ok=True)
        for filename, data in files.items():
            (out / filename).write_bytes(data)

    consumer = bytearray(gen["lib"](chained=chained,
        deps=[(gen["LC_LOAD_DYLIB"], "/usr/lib/libvars.dylib")],
        binds=[("got", 0, 1, "_thread", False, 0)]))
    pos = consumer.index(b"__got".ljust(16, b"\0"))
    consumer[pos:pos+16] = b"__thread_ptrs".ljust(16, b"\0")
    struct.pack_into("<Q", consumer, pos+40, 8)
    struct.pack_into("<I", consumer, pos+64, 0x14)
    out = Path(sys.argv[1]) / ("import-chained" if chained else "import-opcodes")
    out.mkdir(parents=True, exist_ok=True)
    (out / "tplan").write_bytes(images["tplan"])
    (out / "libtplan.dylib").write_bytes(consumer)
    (out / "libSystem.B.dylib").write_bytes(system)
    (out / "libvars.dylib").write_bytes(gen["lib"](
        install="/usr/lib/libvars.dylib", deps=[(gen["LC_LOAD_DYLIB"], provider)],
        exports={"_thread": (1, 0x4200)}, tlv=dict(offsets=[0], data=bytes(8), bss=0),
        binds=[("tlv", 0, 1, "__tlv_bootstrap", False, 0)]))

# Let the ARM64 linker choose the weak lookup ordinal and section layout.
out = Path(sys.argv[1]) / "weak-local"
out.mkdir(parents=True, exist_ok=True)
(out / "tplan").write_bytes(gen["exe"](binds=[("got", 0, 1, "_read_shared", False, 0)]))
(out / "libSystem.B.dylib").write_bytes(system)
with tempfile.TemporaryDirectory() as tmp:
    obj = Path(tmp) / "shared.o"
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-x", "c", "-c", "-", "-o", obj], check=True, text=True,
                   input="__attribute__((weak)) __thread long shared[2];\n"
                         "long read_shared(void) { return shared[0]; }\n")
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
                    "-fixup_chains", "-Z", "-no_uuid", "-no_adhoc_codesign", "-dylib",
                    "-install_name", gen["LIB"], obj, out / "libSystem.B.dylib",
                    "-o", out / "libtplan.dylib"], check=True)
