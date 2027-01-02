"""Signed standalone C05 capacity regression. See README for the host prerequisite."""
from pathlib import Path
import os
import runpy
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
RUN = runpy.run_path(str(ROOT / "tools/run.py"))
PAGE = 16384
LIMIT = 34816
LD = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info"]
CLASSIC = LD + ["-no_fixup_chains"]
FLAGS = ["--aliases", "--verify-signatures", "--large-store"]


def padding(out, i, text, bss):
    src = out / f"pad{i}.s"
    src.write_text(f".section __TEXT,__const\n.space {text * PAGE}\n"
                   f".zerofill __DATA,__bss,Llocal,{bss * PAGE},3\n")
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-ffreestanding", "-c",
                    src, "-o", src.with_suffix(".o")], check=True)


def graph(out, build):
    """141 signed images including a libdyld lookup provider, plus guest dyld."""
    system, fix, main = out / "libSystem.B.dylib", out / "libc05fix.dylib", out / "c05prog"
    version = ["-compatibility_version", "1", "-current_version", "1"]
    subprocess.run(LD + ["-fixup_chains", "-dylib", "-install_name", RUN["LIBSYS"],
                         *version, "-o", system, build / "libsystem.o"], check=True)
    subprocess.run(CLASSIC + ["-dylib", "-install_name", RUN["FIX"], *version,
                              "-o", fix, build / "fix.o", system], check=True)
    cc = ["clang", "--target=arm64-apple-macos14", "-ffreestanding", "-c"]
    subprocess.run(cc + ["-O2", "-fno-stack-protector", "-fno-builtin",
                         ROOT / "fixtures/cpu_frames.c", "-o", out / "cpu.o"], check=True)
    for stem, opts in (("leaf", []), ("provider", ["-DPROVIDER"])):
        subprocess.run(cc + opts + [ROOT / "fixtures/wide_lookup.c", "-o", out / (stem + ".o")],
                       check=True)
    # Separate file bytes and zero-fill to exercise both TST0 and resident mappings.
    for i, (text, bss) in enumerate(((117, 3), (117, 4), (656, 4))):
        padding(out, i, text, bss)
    leaves = []
    for i in range(138):
        name = "/usr/lib/system/libdyld.dylib" if i == 39 else f"/usr/lib/libcpu{i}.dylib"
        obj = out / ("provider.o" if i == 39 else "leaf.o")
        pad = 2 if i == 0 else int(i < 90)
        deps = [p for _, p in leaves[i-38:i]] if i in (38, 76, 114) else []
        dest = out / Path(name).name
        subprocess.run(CLASSIC + ["-dylib", "-install_name", name, "-o", dest, obj,
                                  out / f"pad{pad}.o", *deps], check=True)
        leaves.append((name, str(dest)))
    subprocess.run(CLASSIC + ["-pagezero_size", "0x4000", "-o", main, build / "prog_s.o",
                              out / "cpu.o", system, fix, *[p for _, p in leaves[114:]]],
                   check=True)
    return [(RUN["MAIN"], str(main)), (RUN["LIBSYS"], str(system)), (RUN["FIX"], str(fix)),
            *leaves]


def table_count(data):
    # map_kernel always uses L2[0]'s parent. Both commpages share one leaf.
    # The sparse demand arena has its own sixteen preallocated L3 tables.
    vas = [va for va, _, _ in struct.iter_unpack("<QQQ", data[128:])]
    return len({0} | {va >> 36 for va in vas}) + len({0xfffffc000 >> 25} | {va >> 25 for va in vas})


def check(out, build, host):
    kernel = out / "kernel.elf"
    subprocess.run(["sh", ROOT / "harness/build.sh", out], check=True,
                   env=dict(os.environ, C05_CPU_FRAMES="1", C05_WORKER="1", C05_DISPLAY="1"))
    images = graph(out, build)
    files = {"tstart": str(host), "dyld": str(build / "dyld-lookup")}

    def boot(dest, expected):
        serial = RUN["qemu"](dest, str(kernel), 45, cpu_frames=True)
        if expected not in serial or ("PANIC" in expected and "C05 K ENTER" in serial):
            raise RuntimeError((expected, serial[-500:]))

    for label, layout in RUN["SLIDES"].items():
        slides = dict(layout)
        if label == "s1":
            slides["interp"] = 0x480000000
        flags = FLAGS.copy()
        for i, (name, _) in enumerate(images[3:]):
            base = 0x1000000000 if label == "s1" else 0x2000008000
            # Six images straddle a leaf boundary, as larger dylibs can.
            if i < 6:
                base += 0x1f00000
            flags += ["--slide", f"{name}={base + i * 0x4000000:#x}"]

        def launch(case, extra):
            dest = out / f"{label}-{case}"
            rc, info, err = RUN["tstart"](str(dest), files, slides, images=images,
                                          extra=flags + extra)
            if rc and (rc != 1 or dest.exists()):
                raise RuntimeError((case, info, err))
            return dest, info

        _, old = launch("old", ["--extended-frames"])
        if "store size bound exceeded" not in str(old):
            raise RuntimeError(old)
        dest, info = launch("cpu", ["--cpu-frames"])
        n = info.get("pages", 0)
        if not (34729 <= n <= LIMIT and info["k08_main_slots"] and
                info["k08_main_text_bytes"] and len(info["fixup_counts"]) == 141):
            raise RuntimeError((label, n, info.get("detail")))
        path = dest / "launch.bin"
        data = path.read_bytes()
        tables = table_count(data)
        start, end = struct.unpack_from("<QQ", data, 9 * 8)
        store = (end - start + PAGE - 1) // PAGE
        mapped = n - store - 18  # 16 stack, handoff and TSD
        if store < 17100 or mapped < 17601:
            raise RuntimeError((store, mapped))
        if not (161 <= tables <= 192 and len(data) == 128 + 24 * n):
            raise RuntimeError((tables, len(data)))
        boot(dest, "C05 K EXIT status=37 via=libSystem")
        if f"C05 K CPU tables={tables}\n" not in (dest / "serial.txt").read_text():
            raise RuntimeError("translation table count")
        print(f"PASS {label} 141 signed images plus dyld, {n} pages ({mapped} image, {store} store), {tables} tables")
        for kwargs in ({}, {"cpu_frames": True, "disk": "unused"},
                       {"cpu_frames": True, "catalog": "unused"}):
            try:
                RUN["qemu"](dest, str(kernel), 5, **kwargs)
            except ValueError:
                continue
            raise RuntimeError(kwargs)

        # Descriptor-only negative controls. The signed files remain unchanged.
        for index, value, why in ((6, 2, "bad CPU launch"), (15, 1, "bad CPU launch"),
                                  (13, 144 << 20, "bad CPU launch"),
                                  (17, 0x47f00000, "bad CPU page"),
                                  (17, 0x6a000000, "bad CPU page"),
                                  (20, struct.unpack_from("<Q", data, 17 * 8)[0], "duplicate CPU frame"),
                                  (18, 7, "page permission outside R, RW, RX"),
                                  (5, LIMIT + 1, "too many pages")):
            changed = bytearray(data)
            struct.pack_into("<Q", changed, index * 8, value)
            if index == 5:
                changed.extend(bytes(128 + value * 24 - len(data)))
            path.write_bytes(changed)
            boot(dest, "C05 K PANIC " + why)
        # A separate 64 GiB window for each page consumes two tables per page.
        sparse = bytearray(data)
        for i in range(100):
            struct.pack_into("<Q", sparse, 128 + i * 24, (i + 10) << 36)
        path.write_bytes(sparse)
        boot(dest, "C05 K PANIC out of page tables")
        path.write_bytes(data)
        # Change only zero-fill in the first leaf. Its signed file and
        # the mapped store keep the same size on both layouts.
        name, leaf = images[3]
        original = Path(leaf).read_bytes()
        for pages in (LIMIT, LIMIT + 1):
            padding(out, 2, 656, 4 + pages - n)
            subprocess.run(CLASSIC + ["-dylib", "-install_name", name, "-o", leaf,
                                      out / "leaf.o", out / "pad2.o"], check=True)
            if Path(leaf).stat().st_size != len(original):
                raise RuntimeError("zero-fill changed packed size")
            full, result = launch(pages, ["--cpu-frames"])
            if pages == LIMIT:
                if result.get("pages") != pages:
                    raise RuntimeError(result.get("detail"))
                desc = (full / "launch.bin").read_bytes()
                if (len(desc) != 835712 or (full / "ram.bin").stat().st_size != 544 << 20 or
                        struct.unpack_from("<QQ", desc, 9 * 8) != (start, end) or
                        max(pa for _, pa, _ in struct.iter_unpack("<QQQ", desc[128:])) != 0x69ffc000):
                    raise RuntimeError("full CPU layout")
                boot(full, "C05 K EXIT status=37 via=libSystem")
            elif "OutOfMemory" not in result.get("detail", ""):
                raise RuntimeError(result.get("detail"))
        Path(leaf).write_bytes(original)
        print("PASS signed BSS 34816, 34817 refused, standalone, signing, W^X, frame range, alias, capacity and overflow controls")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
