"""Opt-in tstart CPU staging checks. Uses C05 build inputs, never boots the image."""
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
driver = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {"tstart": str(root / "target/release/tstart"), "dyld": str(build / "dyld")}
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info"]
opts = ["--aliases", "--verify-signatures", "--large-store", "--cpu-frames"]
page = 16384
base = 0x48000000
size = 33792 * page


def check(dest, slides, images, flags, failure=None):
    rc, result, err = driver["tstart"](str(dest), files, slides, images=images, extra=flags)
    if failure:
        code, detail = failure
        if rc != code or detail not in str(result) + err or dest.exists():
            raise RuntimeError((rc, result, err))
        return
    if rc:
        raise RuntimeError((rc, result, err))
    data = (dest / "launch.bin").read_bytes()
    h = struct.unpack_from("<16Q", data)
    assert h[0] == 0x3048434e55414c54 and h[5] == result["pages"] <= 33792
    assert h[6] == 6 and h[12:14] == (base, size) and h[14] == 0x7fffffe000e0
    assert h[15] & 0x20000001 == 0x20000001
    assert len(data) == 128 + 24 * h[5] and (dest / "ram.bin").stat().st_size == size
    vas, pas = set(), set()
    for va, pa, perm in struct.iter_unpack("<3Q", data[128:]):
        assert va % page == pa % page == 0 and base <= pa < base + size
        assert va not in vas and pa not in pas and perm in (1, 3, 5)
        if h[9] <= va < h[10]:
            assert perm == 1
        vas.add(va)
        pas.add(pa)
    assert set(range(h[9], h[10], page)) <= vas
    print("PASS", dest.name, h[5], result["fixup_counts"], flush=True)
    return result


with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    system, fix, main = out / "system", out / "fix", out / "main"
    for path, name, objs in [(system, driver["LIBSYS"], [build / "libsystem.o"]),
                             (fix, driver["FIX"], [build / "fix.o", system])]:
        subprocess.run(ld + ["-fixup_chains", "-dylib", "-install_name", name,
                             "-compatibility_version", "1", "-current_version", "1",
                             "-o", path, *objs], check=True)
    images = [(driver["MAIN"], str(main)), (driver["LIBSYS"], str(system)),
              (driver["FIX"], str(fix))]
    link = ld + ["-no_fixup_chains", "-pagezero_size", "0x4000", "-o", main,
                 build / "prog_s.o", build / "prog.o", system, fix]
    subprocess.run(link, check=True)
    s1 = driver["SLIDES"]["s1"]
    for flags in [opts[1:], opts[:1] + opts[2:], opts[:2] + opts[3:],
                  opts + ["--extended-frames"], opts + ["--ram-base", "0x49000000"],
                  opts + ["--fp-off"], opts + ["--mutate", "sp-misalign"]]:
        check(out / "bad", s1, images, flags, (2, "requires"))
    small = check(out / "small", s1, images, opts)
    # Increase only the low layout stack. Include the pthread frame and
    # leave the nonresident guard its own slot at the frame ceiling.
    count = 16 + 33792 - small["pages"]
    full = check(out / "full", s1, images, opts + ["--stack-size", hex(count * page)])
    assert full["pages"] == 33792
    check(out / "over", s1, images, opts + ["--stack-size", hex((count + 1) * page)],
          (1, "OutOfMemory"))

    # Two signed dependencies cross the 128 MiB store and 303,104 action caps.
    obj, padding = out / "dense.o", out / "padding"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-DSLOT_COUNT=219309", "-c",
                    root / "fixtures/fixup_array.c", "-o", obj], check=True)
    with padding.open("wb") as f:
        f.truncate(65_000_000)
    for i in range(2):
        path = out / f"array{i}"
        name = f"/usr/lib/libarray{i}.dylib"
        subprocess.run(ld + ["-fixup_chains", "-dylib", "-install_name", name,
                             "-sectcreate", "__TEXT", "__padding", padding,
                             "-o", path, obj, system], check=True)
        assert 64 << 20 < path.stat().st_size <= 65 << 20
        images.append((name, str(path)))
        link.append(path)
    subprocess.run(link, check=True)
    check(out / "ordinary", s1, images, opts[:-1], (1, "store size bound exceeded"))
    for label, slides in driver["SLIDES"].items():
        start = 0x3ec000000 if label == "s1" else 0x9ec008000
        flags = opts.copy()
        for i, (name, _) in enumerate(images[-2:]):
            flags.extend(["--slide", f"{name}={start + i * 0x8000000:#x}"])
        launch = check(out / label, slides, images, flags)
        assert launch["pages"] > 9216 and min(launch["fixup_counts"][-2:]) >= 219309
    with path.open("r+b") as f:
        f.seek(0x8000)
        f.write(b"\x01")
    check(out / "modified", slides, images, flags, (1, "signature preflight denied"))
    print("PASS CPU flags, descriptor, store, W^X and tampered dependency controls")
