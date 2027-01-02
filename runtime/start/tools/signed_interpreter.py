# SPDX-License-Identifier: Apache-2.0
"""Host staging only. Build independent signed fixtures with the local toolchain."""
from pathlib import Path
import hashlib
import runpy
import struct
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
driver = runpy.run_path(str(root / "tools/run.py"))
files = {"tstart": str(root / "target/release/tstart")}
cpu = ["--aliases", "--verify-signatures", "--large-store", "--cpu-frames"]
verify = [*cpu, "--verify-interpreter"]
page = 16384


def stage(name, image, flags=verify, error=None, slide="s1"):
    out = work / name
    layout = driver["SLIDES"][slide]
    rc, result, err = driver["tstart"](str(out), files, layout, images=images,
                                       interp=[(driver["DYLD"], str(image))], extra=flags)
    if error:
        if not rc or error not in str(result) + err or out.exists():
            raise RuntimeError((name, rc, result, err))
    else:
        if rc:
            raise RuntimeError((name, rc, result, err))
        data = (out / "launch.bin").read_bytes()
        header = struct.unpack_from("<16Q", data)
        base = layout["interp"]
        assert base <= header[1] < base + page and header[6] == 6
        pages = {va: (pa - header[12], perm)
                 for va, pa, perm in struct.iter_unpack("<3Q", data[128:])}
        raw = image.read_bytes()
        assert page < len(raw) < 2 * page
        with (out / "ram.bin").open("rb") as ram:
            for i, (permission, content) in enumerate([
                (5, raw[:page]), (3, b""), (1, raw[page:])
            ]):
                off, actual = pages[base + i * page]
                assert actual == permission
                ram.seek(off)
                assert ram.read(page) == content.ljust(page, b"\0")
        assert base + 3 * page not in pages
    print("PASS", name, flush=True)


with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    unsigned = work / "dyld-lookup"
    signed = work / "dyld-lookup-signed"
    subprocess.run(["sh", root / "guest/build.sh", work], check=True)
    assert not signed.exists()
    old = unsigned.read_bytes()
    subprocess.run(["sh", root / "guest/build.sh", work, "--signed-lookup"], check=True)
    raw = signed.read_bytes()
    assert unsigned.read_bytes() == old
    print("unsigned / signed", *(hashlib.sha256(b).hexdigest() for b in (old, raw)))
    subprocess.run(["sh", root / "fixtures/build.sh", work], check=True)
    ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
          "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info"]
    system, fix, main = work / "system", work / "fix", work / "main"
    images = [(driver["MAIN"], str(main)), (driver["LIBSYS"], str(system)),
              (driver["FIX"], str(fix))]
    for path, name, objs in [(system, driver["LIBSYS"], [work / "libsystem.o"]),
                             (fix, driver["FIX"], [work / "fix.o", system])]:
        subprocess.run(ld + ["-fixup_chains", "-dylib", "-install_name", name,
                             "-compatibility_version", "1", "-current_version", "1",
                             "-o", path, *objs], check=True)
    subprocess.run(ld + ["-no_fixup_chains", "-pagezero_size", "0x4000", "-o", main,
                         work / "prog_s.o", work / "prog.o", system, fix], check=True)
    stage("default", unsigned, cpu)
    stage("explicit-only", signed, cpu, "load command outside")
    stage("cpu-only", signed, verify[:3] + verify[4:], "requires --cpu-frames")
    stage("missing-signature", unsigned, error="signature command")
    stage("wrong-install-name", fix, error="install name")
    for label, offset, reason in [
        ("text", 4096, "signature preflight denied"),
        ("linkedit", page, "signature preflight denied"),
        ("digest", -1, "signature preflight denied"),
    ]:
        copy = bytearray(raw)
        copy[offset] ^= 1
        damaged = work / (label + ".dylib")
        damaged.write_bytes(copy)
        stage(label, damaged, error=reason)
    trailer = work / "trailer"
    trailer.write_bytes(raw + b"extra")
    stage("trailing-bytes", trailer, error="unsupported interpreter signature")
    for slide in ("s1", "s2"):
        stage(slide, signed, slide=slide)
    assert signed.read_bytes() == raw
