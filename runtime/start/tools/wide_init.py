# SPDX-License-Identifier: Apache-2.0
"""Signed C05 CPU constructor tests with the separate 544 MiB guest harness."""
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
trace = runpy.run_path(str(root / "tools/startup.py"))
guest = runpy.run_path(sys.argv[1])
kernel = sys.argv[2]
build = Path(sys.argv[3]).resolve()
provider = "/usr/lib/system/libdyld.dylib"
flags = ["--aliases", "--verify-signatures", "--large-store", "--cpu-frames", "--verify-interpreter", "--wide-init"]
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info"]
cc = ["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
      "-fno-stack-protector", "-c", root / "fixtures/cpu_init.c"]


def launch(out, label, slides, count, *, wide=True, old=False, error=None):
    files = {"tstart": str(root / "target/release/tstart"),
             "dyld": str(build / ("dyld-lookup-signed" if old else "dyld-lookup-wide"))}
    options = flags if wide else flags[:-1]
    dest = out / "launch"
    rc, data, err = run["tstart"](str(dest), files, slides, images=images,
                                  extra=options + ["--slide", f"{provider}={slides['fix']:#x}"])
    if error:
        if rc != 1 or error not in str(data) or dest.exists():
            raise RuntimeError((rc, data, err))
        return
    if rc or len(data["inits"]) != count:
        raise RuntimeError((rc, data, err))
    desc = (dest / "launch.bin").read_bytes()
    header = struct.unpack_from("<16Q", desc)
    assert header[15] & 0x20000001 == 0x20000001
    pages = {va: (pa, perm) for va, pa, perm in struct.iter_unpack("<QQQ", desc[128:])}
    pa, perm = pages[header[3]]
    assert perm == 1
    with (dest / "ram.bin").open("rb") as ram:
        ram.seek(pa - header[12])
        h = ram.read(16384)
    total, mask = struct.unpack_from("<II", h, 8)
    # 360 bytes for these paths, header, images, TLV and lookup metadata.
    assert total == 360 + 8 * count and mask & 22 == 22 and any(h[-8:])
    paths = total - sum(len(name) + 1 for name, _ in images)
    assert h[paths - 11:paths] == struct.pack("<BBHHBHH", 2, 2, 0, count - 1, 0, count - 1, count)
    assert struct.unpack_from("<II", h, 80) == (count, 3)
    main, returns = trace["targets"](dest, data)
    pcs = returns | {main} | {int(pc, 16) for _, pc in data["inits"]}
    serial = guest["qemu"](str(dest), kernel, 20, sorted(pcs), cpu_frames=True)
    report = trace["diagnose"](data, main, returns, trace["events"](dest / "calls.log"), serial)
    if old:
        if "EXIT status=101 " not in serial or report["entries"] or report["main_entered"]:
            raise RuntimeError((report, serial[-400:]))
    elif ("EXIT status=37 via=libSystem" not in serial or "el1_traps=0" not in serial
          or report["returned"] != count or not report["main_entered"]):
        raise RuntimeError((report, serial[-400:]))
    print("PASS", label, count, "old" if old else "wide", total, data["pages"], flush=True)


with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    subprocess.run(["sh", root.parent / "libsystem/build-protected.sh", work], check=True)
    system, lib, main = work / "system", work / "provider", work / "main"
    subprocess.run(ld + ["-dylib", "-install_name", run["LIBSYS"], "-fixup_chains",
                         "-o", system, work / "libsystem.o", work / "tlv.o",
                         work / "tlv_thunk.o"], check=True)
    subprocess.run(cc + ["-o", work / "main.o"], check=True)
    images = [(run["MAIN"], str(main)), (run["LIBSYS"], str(system)), (provider, str(lib))]
    for n in (64, 65, 245, 255, 256, 302, 320, 321):
        (work / "steps.h").write_text("".join(
            f"__attribute__((constructor)) static void init{i}(void) {{ step({i}); }}\n"
            for i in range(1, n)))
        subprocess.run(cc + ["-I", work, "-DPROVIDER", f"-DCOUNT={n}", "-o", work / "p.o"], check=True)
        subprocess.run(ld + ["-no_fixup_chains", "-dylib", "-install_name", provider,
                             "-o", lib, work / "p.o", system], check=True)
        subprocess.run(ld + ["-no_fixup_chains", "-pagezero_size", "0x4000", "-o", main,
                             work / "main.o", system, lib], check=True)
        for label, slides in run["SLIDES"].items():
            with tempfile.TemporaryDirectory(dir=work) as d:
                if n == 65:
                    launch(Path(d), label, slides, n, wide=False, error="handoff does not fit")
                launch(Path(d), label, slides, n, error="handoff does not fit" if n == 321 else None)
            if n == 64:
                with tempfile.TemporaryDirectory(dir=work) as d:
                    launch(Path(d), label, slides, n, old=True)
        if n == 320:
            content = bytearray(lib.read_bytes())
            content[0x1000] ^= 1
            lib.write_bytes(content)
            for label, slides in run["SLIDES"].items():
                launch(work, label, slides, n, error="signature preflight denied")
    print("PASS default 65, wide 321 and tamper refusals on both layouts")
