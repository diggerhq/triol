"""K08 preflight and staged code comparison with real linker signatures."""
from pathlib import Path
import struct
import os
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "tools/run.py"))
build = Path(sys.argv[1]).resolve() / "build"
files = {n: str(build / n) for n in ("c05prog", "libSystem.B.dylib", "libc05fix.dylib", "dyld", "kernel.elf")}
files["tstart"] = str(root / "target/debug/tstart")
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
      "-no_uuid", "-adhoc_codesign", "-no_function_starts", "-no_data_in_code_info",
      "-no_fixup_chains"]


def signed_system(out):
    system = out / "libSystem.B.dylib"
    subprocess.run([flag for flag in ld if flag != "-no_fixup_chains"] +
                   ["-fixup_chains", "-dylib", "-install_name", run["LIBSYS"],
                    "-compatibility_version", "1", "-current_version", "1",
                    "-o", system, build / "libsystem.o"], check=True)

    return system


def dense_exports(out, signed, opts):
    # Keep the normal fix_state binding and constructor, with enough additional
    # leaves to exceed the default node budget even before counting branches.
    source = out / "exports.s"
    obj = out / "exports.o"
    with source.open("w") as asm:
        asm.write(".text\n")
        for i in range(32768):
            asm.write(f".globl _wide{i:05}\n_wide{i:05}: ret\n")
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-c", source, "-o", obj],
                   check=True)
    lib = out / "exports.dylib"
    inputs = dict(signed, **{"libc05fix.dylib": str(lib)})
    large = [*opts, "--large-store"]
    for case, flags, refusal in [
        ("unsigned", large, "export trie too large"),
        ("default", opts, "export trie too large"),
        ("large", large, None),
        ("tampered", large, "signature preflight denied"),
    ]:
        if case in ("unsigned", "default"):
            link = list(ld)
            if case == "unsigned":
                link[link.index("-adhoc_codesign")] = "-no_adhoc_codesign"
            subprocess.run(link + ["-dylib", "-install_name", run["FIX"],
                                   "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
                                   "-o", lib, build / "fix.o", obj, files["libSystem.B.dylib"]],
                           check=True)
        if case == "tampered":
            data = bytearray(lib.read_bytes())
            data[0x1000] ^= 1
            lib.write_bytes(data)
        for label, slides in run["SLIDES"].items():
            dest = out / f"exports-{case}-{label}"
            rc, result, err = run["tstart"](str(dest), inputs, slides, extra=flags)
            if refusal:
                if rc != 1 or refusal not in result.get("detail", "") or dest.exists():
                    raise RuntimeError((case, result, err))
            else:
                if rc:
                    raise RuntimeError((case, result, err))
                serial = run["qemu"](str(dest), files["kernel.elf"], 15)
                if "C05 K EXIT status=37 via=libSystem" not in serial:
                    raise RuntimeError(serial[-600:])
            print("PASS dense exports", case, label)


def dense_fixups(out, lib, opts):
    system = signed_system(out)

    def array(index, slots, chained=False, signed=True):
        obj = out / f"array-{slots}.o"
        if not obj.exists():
            subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                            "-fno-stack-protector", f"-DSLOT_COUNT={slots}", "-c",
                            root / "fixtures/fixup_array.c", "-o", obj], check=True)
        name = f"/usr/lib/libarray{index}.dylib"
        path = out / Path(name).name
        flags = list(ld)
        if chained:
            flags[flags.index("-no_fixup_chains")] = "-fixup_chains"
        if not signed:
            flags[flags.index("-adhoc_codesign")] = "-no_adhoc_codesign"
        subprocess.run(flags + ["-dylib", "-install_name", name, "-o", path, obj, system], check=True)
        return name, str(path)

    def check(case, libraries, options, refusal=None, total=None):
        main = out / f"dense-{case}"
        subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", main, build / "prog_s.o",
                             build / "prog.o", system, lib, *[p for _, p in libraries]], check=True)
        images = [(run["MAIN"], str(main)), (run["LIBSYS"], str(system)),
                  (run["FIX"], str(lib)), *libraries]
        for variant, (label, slides) in enumerate(run["SLIDES"].items()):
            flags = list(options)
            for j, (install, _) in enumerate(libraries):
                va = 0x400000000 + variant * 0x10000000 + j * 0x1000000
                flags += ["--slide", f"{install}={va:#x}"]
            dest = out / f"dense-{case}-{label}"
            rc, launch, err = run["tstart"](str(dest), files, slides, extra=flags, images=images)
            if refusal:
                reason, detail = refusal
                if (rc != 1 or launch.get("reason") != reason or
                        detail not in launch.get("detail", "") or dest.exists()):
                    raise RuntimeError((case, launch, err))
                print("PASS refused", case, reason, label)
                continue
            if rc:
                raise RuntimeError((launch, err))
            counts = launch["fixup_counts"]
            if total is not None and sum(counts) != total:
                raise RuntimeError((case, total, counts))
            pcs = [int(pc, 16) for _, pc in launch["inits"]]
            arrays = [r for r in launch["regions"] if r["name"].startswith("libarray")
                      and r["name"].endswith(":__TEXT")]
            if len(arrays) != len(libraries) or not all(
                    any(int(r["va"], 16) <= pc < int(r["va"], 16) + int(r["len"], 16)
                        for pc in pcs) for r in arrays):
                raise RuntimeError("missing pointer-array initializer")
            serial = run["qemu"](str(dest), files["kernel.elf"], 15)
            if "C05 K EXIT status=37 via=libSystem" not in serial:
                raise RuntimeError(serial[-600:])
            print("PASS signed fixups", case, sum(counts), label, counts)
        if not refusal:
            return counts

    # Three arrays exceed the signed text probe's 153,188 fixups.
    libraries = [array(i, 51200) for i in range(4)]
    aggregate = ("too_many", "fixups")
    check("default", libraries[:3], ["--aliases"], aggregate)
    counts = check("verified", libraries[:3], opts)
    check("normal-over", libraries, opts, aggregate)

    # Account for the main, libSystem, fixture and compiler-generated actions
    # outside each array. Change just one slot at the large-store boundary.
    large = [*opts, "--large-store"]
    libraries.append(array(4, 51200))
    limit = 303104
    overhead = counts[3] - 51200
    last = limit - sum(counts[:3]) - 5 * 51200 - 6 * overhead
    check("large", libraries + [array(5, last)], large, total=limit)
    check("large-over", libraries + [array(5, last + 1)], large, aggregate)
    # Classic constructors use a rebased pointer. Chained images may
    # instead use an initializer offset, so measure each format separately.
    for chained in (False, True):
        fmt = "chain" if chained else "classic"
        base = check(fmt, [array(0, 65536 - overhead, chained)], opts)
        extra = base[3] - (65536 - overhead)
        refusal = ("too_many_fixups", "/usr/lib/libarray0.dylib")
        check(fmt + "-default-over", [array(0, 65537 - extra, chained)], opts, refusal)
        check(fmt + "-unsigned", [array(0, 65537 - extra, chained, False)], large, refusal)
        for size in (67287, 67303, 69632):
            check(f"{fmt}-{size}", [array(0, size - extra, chained)], large,
                  total=sum(base[:3]) + size)
        # Keep the enlarged image parseable but invalidate a signed text page.
        path = out / "libarray0.dylib"
        data = bytearray(path.read_bytes())
        data[0x1000] ^= 1
        path.write_bytes(data)
        check(fmt + "-tampered", [(refusal[1], str(path))], large,
              ("image_mismatch", "signature preflight denied"))
        check(fmt + "-over", [array(0, 69633 - extra, chained)], large, refusal)


def wide_store(out, lib, opts, lookup=False):
    # Keep direct dependencies below the per-image limit. A second level
    # exercises graph indices above bit 63 in the aliases profile.
    system = signed_system(out)
    if lookup:
        for stem, flags in [("leaf", []), ("provider", ["-DPROVIDER"])]:
            subprocess.run(["clang", "--target=arm64-apple-macos14", "-ffreestanding",
                            *flags, "-c", root / "fixtures/wide_lookup.c",
                            "-o", out / (stem + ".o")], check=True)
    leaves = []
    for i in range(157 if lookup else 77):
        name = f"/usr/lib/libwide{i}.dylib"
        obj = build / "libsystem.o"
        if lookup:
            obj = out / "leaf.o"
            if i == 39:
                name = "/usr/lib/system/libdyld.dylib"
                obj = out / "provider.o"
        path = out / Path(name).name
        # Chain groups of 38 to keep every image below 64 direct dependencies.
        deps = [p for _, p in leaves[i-38:i]] if i == 38 or (lookup and i in (76, 114)) else []
        subprocess.run(ld + ["-dylib", "-install_name", name, "-o", path,
                             obj, *deps], check=True)
        leaves.append((name, str(path)))
    for count in ((80, 107, 128, 160) if lookup else (72, 80)):
        wide = out / f"wide{count}"
        libs = leaves[:count - 3]
        direct = libs[114:] if count > 128 else libs[76:] if lookup else libs[38:]
        subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", wide, build / "prog_s.o",
                             build / "prog.o", str(system), lib,
                             *[p for _, p in direct]], check=True)
        images = [(run["MAIN"], str(wide)), (run["LIBSYS"], str(system)),
                  (run["FIX"], str(lib)), *libs]
        dest = out / f"default-{count}"
        rc, error, _ = run["tstart"](str(dest), files, run["SLIDES"]["s1"], extra=opts,
                                     images=images)
        if rc != 1 or "too many entries" not in str(error) or dest.exists():
            raise RuntimeError(("default store overflow", error))
        flags = opts + ["--large-store"]
        # At 64 MiB spacing each leaf needs its own 32 MiB L3 window.
        base, stride = (0x1000000000, 0x4000000) if count > 80 else (0x400000000, 0x1000000)
        if count == 160:  # Share L3 windows within the unchanged table pool.
            stride = 0x1000000
        for i, (name, _) in enumerate(libs):
            flags += ["--slide", f"{name}={base + i * stride:#x}"]
        if count == 160:
            # One extra store entry must fail before writing a launch.
            dest = out / "wide-overflow"
            rc, error, _ = run["tstart"](str(dest), files, run["SLIDES"]["s1"], extra=flags,
                                         images=images + [("/extra", libs[0][1])])
            if rc != 1 or "too many entries" not in str(error) or dest.exists():
                raise RuntimeError(("large store overflow", error))
            # A distinct L2 and L3 per leaf still exceeds the fixed table pool.
            sparse = opts + ["--large-store"]
            for i, (name, _) in enumerate(libs):
                sparse += ["--slide", f"{name}={(i + 2) << 36:#x}"]
            dest = out / "table-overflow"
            rc, launch, err = run["tstart"](str(dest), files, run["SLIDES"]["s1"],
                                            extra=sparse, images=images,
                                            interp=[(run["DYLD"], str(build / "dyld-lookup"))])
            if rc:
                raise RuntimeError((launch, err))
            serial = run["qemu"](str(dest), files["kernel.elf"], 10)
            if "C05 K PANIC out of page tables" not in serial or "C05 K ENTER" in serial:
                raise RuntimeError(serial[-500:])
            print("PASS refused sparse table overflow before EL0")
        for label, slides in run["SLIDES"].items():
            dest = out / f"wide-{count}-{label}"
            interp = [(run["DYLD"], str(build / "dyld-lookup"))] if lookup else None
            rc, launch, err = run["tstart"](str(dest), files, slides, extra=flags,
                                            images=images, interp=interp)
            if rc:
                raise RuntimeError((launch, err))
            texts = {r["name"] for r in launch["regions"] if r["name"].startswith("libwide")
                     and r["name"].endswith(":__TEXT")}
            if len(texts) != len(libs) - int(lookup):
                raise RuntimeError("missing wide dependencies")
            serial = run["qemu"](str(dest), files["kernel.elf"], 10)
            if "C05 K EXIT status=37 via=libSystem" not in serial:
                raise RuntimeError(serial[-500:])
            print("PASS signed large store", count, "images plus dyld", label)
            if lookup:
                # The lookup handoff ends with event triples then all image paths.
                ram = dest / "ram.bin"
                data = bytearray(ram.read_bytes())
                header, = [i for i in range(0, len(data), 0x4000) if data[i:i+4] == b"TSH0"]
                end = header + struct.unpack_from("<I", data, header + 8)[0]
                paths = end - sum(len(path) + 1 for path, _ in images)
                first = paths - 3 * len(libs)
                indices = data[first:paths:3]
                if data[first-1] != len(libs) or sorted(indices) != list(range(3, count)):
                    raise RuntimeError("unexpected wide Objective-C schedule")
                # Duplicate a high index without changing either initializer bound.
                data[first + 3 * indices.index(count - 2)] = count - 1
                ram.write_bytes(data)
                serial = run["qemu"](str(dest), files["kernel.elf"], 10)
                if "C05 K EXIT status=101 via=other" not in serial:
                    raise RuntimeError((label, serial[-500:]))
                print("PASS rejected duplicate Objective-C image", count - 1, label)


def peer_exec(out, inputs, opts, pack, old_kernel):
    """Two live copies of one signed peer, plus the dual-service path."""
    dual, pipe = out / "peer-dual", out / "peer-pipe"
    for kernel, env in [(dual, [
            "C05_BOOTSTRAP_SERVICE=com.apple.coreservices.launchservicesd.mach",
            "C05_BOOTSTRAP_SECOND_SERVICE=com.apple.coreservices.launchservicesd"]),
            (pipe, ["C05_SAMPLE_FILES=1"])]:
        kernel.mkdir()
        subprocess.run(["env", "C05_PEER_CHILD=1",
                        "C05_PARENT_EXEC=" + os.getenv("C05_TEST_PARENT_EXEC", "0"), *env, "sh",
                        root / "harness/build.sh", kernel], check=True)

    # Use the wide_store dependency grouping and a signed immutable section.
    # Exercise table pressure as well as page count without a giant RW stack.
    flags = opts + ["--large-store"]
    leaves = []
    for i in range(102):
        name = f"/usr/lib/libpeer{i}.dylib"
        path = out / Path(name).name
        deps = [p for _, p in leaves[i-38:i]] if i in (38, 76) else []
        subprocess.run(ld + ["-dylib", "-install_name", name, "-o", path,
                             build / "libsystem.o", *deps], check=True)
        leaves.append((name, str(path)))
        flags += ["--slide", f"{name}={0x1000000000 + i * 0x4000000:#x}"]
    obj, main, fill = out / "peer.o", out / "peer", out / "fill"
    with fill.open("wb") as f:
        f.truncate(3180 * 16384)
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-DC05_PEER_PROBE",
                    f"-DPEER_LOW_HANDOFF={run['SLIDES']['s1']['handoff']}ul",
                    f"-DPEER_HIGH_HANDOFF={run['SLIDES']['s2']['handoff']}ul", "-c",
                    root / "fixtures/commpage.c", "-o", obj], check=True)
    launcher = out / "peer-launcher"
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", launcher, obj,
                         files["libSystem.B.dylib"]], check=True)
    images = [(run["MAIN"], str(main)), (run["LIBSYS"], files["libSystem.B.dylib"]),
              (run["FIX"], files["libc05fix.dylib"]), *leaves]
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-sectcreate", "__TEXT", "__payload",
                         fill, "-o", main, obj, images[1][1], images[2][1],
                         *[p for _, p in leaves[76:]]], check=True)
    catalog = out / "peer-catalog"
    for label, slides in run["SLIDES"].items():
        parent = out / ("bootstrap-X" + label)

        def check(kernel, status, launch=parent):
            serial = run["qemu"](str(launch), str(kernel / "kernel.elf"), 30, catalog=catalog)
            if (f"C05 K EXIT status={status} via=libSystem" not in serial
                    or "el1_traps=0" not in serial):
                raise RuntimeError((kernel, status, serial[-1000:]))

        dest = out / ("peer-" + label)
        # The fixture text can grow across a page boundary. Keep the
        # measured mapping count fixed by adjusting only the test stack.
        stack = 37
        for attempt in range(2):
            rc, info, err = run["tstart"](str(dest), files, slides, images=images,
                extra=flags + ["--stack-size", hex(stack * 16384)], args=[run["MAIN"], "S"])
            if rc or info["pages"] == 6986 or attempt:
                break
            stack += 6986 - info["pages"]
            dest = out / ("peer-adjusted-" + label)
        if rc or info["pages"] != 6986:
            raise RuntimeError((label, info.get("pages"), err))
        pack(catalog, [dest], peer_child=True)
        check(old_kernel, 60)
        check(dual, 37)
        stream = out / ("peer-stream-" + label)
        rc, result, err = run["tstart"](str(stream), dict(files, c05prog=str(launcher)), slides,
                                       extra=opts, args=[run["MAIN"], "S"])
        if rc:
            raise RuntimeError((result, err))
        check(pipe, 37, stream)
        print("PASS signed peer 105 images, 6986 pages, R/RX protection and private stream state", label)

        if os.getenv("C05_TEST_PARENT_EXEC") == "1":
            # Same peer entry for the replacement and its fork/exec reader.
            # Stage a distinct trusted writer path for the parked first job.
            writer = out / ("peer-writer-" + label)
            path = "/bin/writer"
            rc, info, err = run["tstart"](str(writer), files, slides, main=path,
                images=[(path, str(launcher)), *images[1:3]], args=[path, "w"],
                extra=opts + ["--slide", f"{path}={slides['exe']:#x}"])
            if rc:
                raise RuntimeError((info, err))
            boot = out / ("parent-exec-" + label)
            rc, info, err = run["tstart"](str(boot), dict(files, c05prog=str(launcher)),
                slides, extra=opts, args=[run["MAIN"], "j"])
            if rc:
                raise RuntimeError((info, err))
            pack(catalog, [writer, dest], peer_child=True)
            check(pipe, 37, boot)
            # An unsigned second entry must be rejected before vector copy.
            with catalog.open("r+b") as f:
                f.seek(16 + 1040)
                offset, = struct.unpack("<Q", f.read(8))
                f.seek(offset + 15 * 8)
                f.write(bytes(8))
            check(pipe, 115, boot)
            # The parent has a smaller private range than either child.
            data = bytearray((dest / "launch.bin").read_bytes())
            words = struct.unpack(f"<{len(data)//8}Q", data)
            private = 1 + words[18::3].count(3)
            for i in range(18, len(words), 3):
                if private == 1537:
                    break
                if words[i] == 1 and words[i-2] != words[3]:
                    struct.pack_into("<Q", data, i * 8, 3)
                    private += 1
            if private != 1537:
                raise RuntimeError("insufficient read-only frames")
            with catalog.open("r+b") as f:
                f.seek(offset)
                f.write(data)
            check(pipe, 115, boot)
            print("PASS signed parent exec, rollback, rights and fork restoration", label)

    # Size the private bank independently of total pages. The handoff needs
    # its own copy in addition to every RW page, including the main TSD.
    desc = (parent / "launch.bin").read_bytes()
    current = struct.unpack(f"<{len(desc)//8}Q", desc)[18::3].count(3)
    for private in (2048, 2049):
        dest = out / f"peer-private-{private}"
        stack = (16 + private - current - 1) * 16384
        rc, info, err = run["tstart"](str(dest), inputs, dict(slides, stack_top=0x7ffff0000000),
            extra=opts + ["--large-store", "--stack-size", hex(stack)], args=[run["MAIN"], "X"])
        if rc:
            raise RuntimeError((info, err))
        try:
            pack(catalog, [dest], peer_child=True)
        except ValueError as error:
            if private != 2049 or str(error) != "too many private child pages":
                raise
            continue
        if private != 2048:
            raise RuntimeError("private bank overflow accepted")
        check(dual, 37)
        # Change one additional immutable page to RW in the packed copy.
        # Kernel accounting must refuse it before replacing the child.
        data = (dest / "launch.bin").read_bytes()
        words = struct.unpack(f"<{len(data)//8}Q", data)
        slot = next(i for i in range(18, len(words), 3)
                    if words[i] == 1 and words[i-2] != words[3])
        with catalog.open("r+b") as f:
            f.seek(0x4000 + 8 * slot)
            f.write(struct.pack("<Q", 3))
        check(dual, 60)
    print("PASS private peer bank 2048, packer and kernel refused 2049")


def large_exec(out, inputs, opts, pack, dual):
    # Match the listener footprint with a signed fixture and enlarged stack.
    # Keep the parent small, and move the high child stack below the TSD.
    listener = out / "large-listener"
    pipe = out / "large-pipe"
    for profile, env in [(listener, [
            "C05_BOOTSTRAP_SERVICE=com.apple.coreservices.launchservicesd.mach",
            "C05_BOOTSTRAP_SECOND_SERVICE=com.apple.coreservices.launchservicesd"]),
            (pipe, ["C05_SAMPLE_FILES=1"])]:
        profile.mkdir()
        subprocess.run(["env", "C05_LARGE_CHILD=1", *env, "sh",
                        root / "harness/build.sh", profile], check=True)

    for label, slides in run["SLIDES"].items():
        parent = out / ("bootstrap-X" + label)
        stream = out / ("stream-" + label)
        catalog = out / ("large-catalog-" + label)
        wide = dict(slides, stack_top=min(slides["stack_top"], 0x7ffff0000000))
        base = struct.unpack_from("<Q", (parent / "launch.bin").read_bytes(), 40)[0]

        def check(kernel, status, launch=parent):
            serial = run["qemu"](str(launch), str(kernel / "kernel.elf"), 30, catalog=catalog)
            if (f"C05 K EXIT status={status} via=libSystem" not in serial
                    or "el1_traps=0" not in serial):
                raise RuntimeError((label, kernel, status, serial[-1000:]))

        def refuse(path, large):
            try:
                pack(catalog, [path], large_child=large)
            except ValueError as error:
                if str(error) == "expected verified C05 launch":
                    return
                raise
            raise RuntimeError(("unexpected exec acceptance", path, large))

        pack(catalog, [parent])
        check(listener, 60)  # v1 catalog cannot select v2 offsets
        for count in (4627, 5120, 5121):
            with tempfile.TemporaryDirectory(dir=out) as tmp:
                path = Path(tmp) / "child"
                stack = (16 + count - base) * 0x4000
                rc, info, err = run["tstart"](str(path), inputs, wide,
                    extra=opts + ["--large-store", "--stack-size", hex(stack)],
                    args=[run["MAIN"], "X"])
                if rc or info["pages"] != count:
                    raise RuntimeError((count, info, err))
                refuse(path, False)
                if count > 5120:
                    refuse(path, True)
                    continue
                pack(catalog, [path], large_child=True)
                if catalog.stat().st_size != 0x4000 + 0x20000 + count * 0x4000:
                    raise RuntimeError("wrong large exec layout")
                check(dual, 60)
                check(listener, 37)
                if count == 5120:
                    check(pipe, 37, stream)  # two live, independent banks
                    # Corrupt only the packed copy. Exec must return before
                    # committing even if a packer check was bypassed.
                    for slot, value in [(5, 5121), (15, 0), (6, 4)]:
                        with catalog.open("r+b") as f:
                            f.seek(0x4000 + 8 * slot)
                            original = f.read(8)
                            f.seek(-8, 1)
                            f.write(struct.pack("<Q", value))
                        check(listener, 60)
                        with catalog.open("r+b") as f:
                            f.seek(0x4000 + 8 * slot)
                            f.write(original)
        print("PASS large signed exec 4627/5120, both banks, version, overflow and signing refusals", label)


with tempfile.TemporaryDirectory() as tmp:
    out = Path(tmp)
    subprocess.run(["clang", root / "fixtures/export.c", "-o", out / "prefix"], check=True)
    subprocess.run([out / "prefix"], check=True)
    main = out / "c05prog"
    lib = out / "libc05fix.dylib"
    subprocess.run(ld + ["-dylib", "-install_name", run["FIX"], "-compatibility_version", "1.0.0",
                         "-current_version", "1.0.0", "-o", lib, build / "fix.o",
                         files["libSystem.B.dylib"]], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", main, build / "prog_s.o",
                         build / "prog.o", files["libSystem.B.dylib"], lib], check=True)
    signed = dict(files, c05prog=str(main))
    signed[lib.name] = str(lib)
    opts = ["--aliases", "--verify-signatures"]
    dense_exports(out, signed, opts)
    dense_fixups(out, lib, opts)
    wide_store(out, lib, opts)
    (out / "lookup-wide").mkdir()
    wide_store(out / "lookup-wide", lib, opts, lookup=True)
    # A large malformed input must reach normal parsing only on opt-in.
    oversized = out / "oversized"
    with oversized.open("wb") as f:
        f.truncate(100 << 20)  # Above the old 80 MiB preflight limit.
    for flags in [[], opts, opts + ["--large-store"], ["--large-store"]]:
        dest = out / "large-refusal"
        proc = subprocess.run([files["tstart"], "--main", run["MAIN"], "--image",
                               f"{run['MAIN']}={oversized}", "--out", dest, *flags],
                              capture_output=True, text=True)
        reason = proc.stdout + proc.stderr
        if (proc.returncode != (2 if flags == ["--large-store"] else 1) or dest.exists() or
                (flags == opts + ["--large-store"] and '"reason":"malformed"' not in reason) or
                ("store size bound exceeded" in reason) != ("--large-store" not in flags) or
                ("--large-store" in flags and "--verify-signatures" not in flags and
                 "requires --verify-signatures" not in reason)):
            raise RuntimeError((flags, reason))
    print("PASS bounded large store preflight")
    for label, slides in run["SLIDES"].items():
        dest = out / label
        usable = 0x40000 if label == "s1" else 0x80000
        rc, result, err = run["tstart"](str(dest), signed, slides,
                                       extra=opts + (["--large-store"] if label == "s2" else []) + ["--stack-size", hex(usable)])
        if rc or not result["k08_main_slots"] or not result["k08_main_text_bytes"]:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        top = slides["stack_top"]
        guard = top - usable - 0x4000
        expected = f"main_stack={top:#x},{usable:#x},{guard:#x},{usable+0x4000:#x}"
        if (int(result["guard"], 16) != guard or result["apple"].count(expected) != 1
                or serial.splitlines().count("apple=" + expected) != 1):
            raise RuntimeError((label, expected, result["apple"], serial[-500:]))
        print("PASS verified main stack and dylib", label)
    # Grow the low stack only. The high stack would overlap the TSD.
    slides = run["SLIDES"]["s1"]
    rc, base, err = run["tstart"](str(out / "low-base"), signed, slides, extra=opts)
    if rc:
        raise RuntimeError((base, err))
    for extra in [[], ["--large-store", "--ram-base", "0x49000000"]]:
        dest = out / "invalid-extended"
        rc, _, err = run["tstart"](str(dest), signed, slides, extra=opts + extra + ["--extended-frames"])
        if rc != 2 or dest.exists() or "requires --large-store and default RAM base" not in err:
            raise RuntimeError(err)
    for count in (8192, 8193, 8647, 9216, 9217):
        limit = 9216 if count > 8193 else 8192
        flags = opts + ["--large-store"] + (["--extended-frames"] if limit == 9216 else [])
        dest = out / f"large-{count}"
        stack = (16 + count - base["pages"]) * 0x4000
        rc, launch, err = run["tstart"](str(dest), signed, slides,
                                       extra=flags + ["--stack-size", hex(stack)])
        if count > limit:
            if rc != 1 or dest.exists() or "OutOfMemory" not in launch.get("detail", ""):
                raise RuntimeError((launch, err))
            continue
        if rc or launch["pages"] != count or (dest / "ram.bin").stat().st_size != limit * 0x4000:
            raise RuntimeError((launch, err))
        serial = run["qemu"](str(dest), files["kernel.elf"], 20)
        if f"C05 K ENTER pages={count}" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        desc = dest / "launch.bin"
        data = bytearray(desc.read_bytes())
        if count == 8647:
            try:
                run["qemu"](str(dest), files["kernel.elf"], 10, catalog="unused")
            except ValueError as error:
                if str(error) != "guest frames overlap child catalog":
                    raise
            else:
                raise RuntimeError("accepted overlapping catalog")
            # A legacy pool cannot back the extended page list.
            struct.pack_into("<Q", data, 13 * 8, 128 << 20)
        else:
            struct.pack_into("<Q", data, 40, count + 1)
        desc.write_bytes(data)
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if "C05 K PANIC too many pages" not in serial or "C05 K ENTER" in serial:
            raise RuntimeError(serial[-500:])
    print("PASS signed standalone 8192/8647/9216 pages, catalog overlap and pool bounds")
    slides = run["SLIDES"]["s2"]

    def reject(name, inputs, flags, detail):
        dest = out / name
        rc, result, err = run["tstart"](str(dest), inputs, slides, extra=flags)
        if rc != 1 or detail not in result.get("detail", "") or (dest / "launch.bin").exists():
            raise RuntimeError((name, result, err))
        print("PASS refused", name)
    reject("default", signed, [], "UnsupportedCommand")
    reject("aliases", signed, ["--aliases"], "UnsupportedCommand")
    reject("unsigned", files, opts, "signature command")
    for path in (main, lib):
        bad = out / ("bad-" + path.name)
        data = bytearray(path.read_bytes())
        data[0x1000] ^= 1
        bad.write_bytes(data)
        reject("tampered-" + path.name, {**signed, path.name: str(bad)}, opts, "signature preflight denied")

    # Add opaque split-segment metadata to our own unsigned fixture, then
    # generate an ad hoc signature covering both the command and its payload.
    sign = runpy.run_path(str(root.parents[1] / "integration/signatures/fixtures.py"))["signature"]
    unsigned = out / "padded.dylib"
    subprocess.run([flag if flag != "-adhoc_codesign" else "-no_adhoc_codesign" for flag in ld]
                   + ["-headerpad", "0x100", "-dylib", "-install_name", run["FIX"],
                      "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
                      "-o", unsigned, build / "fix.o", files["libSystem.B.dylib"]], check=True)
    subprocess.run([sys.executable, "-I", root / "tools/round_linkedit.py", unsigned], check=True)
    raw = bytearray(unsigned.read_bytes())
    count, size = struct.unpack_from("<II", raw, 16)
    cursor = 32
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", raw, cursor)
        if cmd == 0x19:
            segment = raw[cursor+8:cursor+24].rstrip(b"\0")
            if segment == b"__LINKEDIT":
                link = cursor
            if segment == b"__TEXT":
                text_size, = struct.unpack_from("<Q", raw, cursor+48)
                first, = struct.unpack_from("<I", raw, cursor+120)
        cursor += length
    if cursor != 32 + size or first < cursor + 48 or any(raw[cursor:cursor+48]):
        raise RuntimeError("insufficient fixture padding")
    raw.extend(bytes(-len(raw) % 16))
    start = len(raw)
    raw.extend(bytes(16))
    stop = len(raw)
    def split(name, offset, length, width=16, copies=1):
        data = raw.copy()
        record = struct.pack("<4I", 0x1e, width, offset, length)[:width].ljust(width, b"\0")
        n = len(sign(data, text_size))
        commands = copies * record + struct.pack("<4I", 0x1d, 16, stop, n)
        struct.pack_into("<II", data, 16, count + copies + 1, size + len(commands))
        data[cursor:cursor+len(commands)] = commands
        fileoff, = struct.unpack_from("<Q", data, link+40)
        struct.pack_into("<Q", data, link+48, stop + n - fileoff)
        path = out / (name + ".dylib")
        path.write_bytes(data + sign(data, text_size))
        return {**signed, lib.name: str(path)}
    for label, slides in run["SLIDES"].items():
        dest = out / ("split-" + label)
        rc, result, err = run["tstart"](str(dest), split(label, start, 16), slides, extra=opts)
        if rc:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if "init_pid_matches=1" not in serial or "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        print("PASS signed split metadata", label)
    for name, fields in [("short", (start, 16, 8)), ("long", (start, 16, 24)),
                         ("duplicate", (start, 16, 16, 2)), ("text", (0, 16)),
                         ("overflow", (0xffffffff, 2)), ("signature", (start, 17)),
                         ("past-end", (stop, 0x10000))]:
        reject(name, split(name, *fields), opts, "invalid metadata")
    unsigned_data = raw.copy()
    struct.pack_into("<II", unsigned_data, 16, count + 1, size + 16)
    struct.pack_into("<4I", unsigned_data, cursor, 0x1e, 16, start, 16)
    fileoff, = struct.unpack_from("<Q", raw, link+40)
    struct.pack_into("<Q", unsigned_data, link+48, stop - fileoff)
    unsigned.write_bytes(unsigned_data)
    reject("unsigned-split", {**signed, lib.name: str(unsigned)}, opts, "UnsupportedCommand")
    tampered = split("payload", start, 16)
    payload = Path(tampered[lib.name])
    data = bytearray(payload.read_bytes())
    data[start] ^= 1
    payload.write_bytes(data)
    reject("tampered-split", tampered, opts, "signature preflight denied")

    # ld64.lld ignores -init. Insert LC_ROUTINES_64 into our own header
    # padding before signing. The ordinary constructor checks the early call.
    routine = out / "routine.dylib"
    early = out / "early.o"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-DC05_ROUTINE", "-c", root / "fixtures/fix.c",
                    "-o", early], check=True)
    subprocess.run([flag if flag != "-adhoc_codesign" else "-no_adhoc_codesign" for flag in ld]
                   + ["-headerpad", "0x100", "-dylib", "-install_name", run["FIX"],
                      "-compatibility_version", "1.0.0", "-current_version", "1.0.0",
                      "-o", routine, early, files["libSystem.B.dylib"]], check=True)
    data = bytearray(routine.read_bytes())
    ncmd, width = struct.unpack_from("<II", data, 16)
    pos = 32
    code = edit = entry = None
    for _ in range(ncmd):
        kind, length = struct.unpack_from("<II", data, pos)
        if kind == 0x19:
            name = data[pos+8:pos+24].rstrip(b"\0")
            if name == b"__LINKEDIT":
                edit = pos
            if name == b"__TEXT":
                code, = struct.unpack_from("<Q", data, pos+48)
                begin, = struct.unpack_from("<I", data, pos+120)
        pos += length
    symbols = subprocess.check_output(["llvm-nm", routine], text=True)
    entry, = [int(line.split()[0], 16) for line in symbols.splitlines() if line.endswith(" _fix_first")]
    if not code or not edit or pos != 32 + width or begin < pos + 88 or any(data[pos:pos+88]):
        raise RuntimeError("invalid routine fixture layout")
    data.extend(bytes(-len(data) % 16))
    length = len(sign(data, code))
    struct.pack_into("<II", data, 16, ncmd+2, width+88)
    struct.pack_into("<II8Q4I", data, pos, 0x1a, 72, entry, *([0]*7), 0x1d, 16, len(data), length)
    off, = struct.unpack_from("<Q", data, edit+40)
    used = len(data) + length - off
    struct.pack_into("<Q", data, edit+32, (used + 16383) & ~16383)
    struct.pack_into("<Q", data, edit+48, used)
    routine.write_bytes(data + sign(data, code))
    for label, slides in run["SLIDES"].items():
        dest = out / ("routine-" + label)
        rc, result, err = run["tstart"](str(dest), {**signed, lib.name: str(routine)}, slides, extra=opts)
        if rc:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if not all(s in serial for s in ("init_lib_seen=1", "init_exe_seen=2",
                                         "C05 K EXIT status=37 via=libSystem")):
            raise RuntimeError(serial[-800:])
        print("PASS signed LC_ROUTINES_64 before constructors", label)

    # The executable and fixture keep their original libSystem ordinals.
    # Only the umbrella exposes the implementation library via re-export.
    provider = "/usr/lib/system/libexample.dylib"
    leaf = out / "leaf"
    umbrella = out / "umbrella"
    dylib = [flag for flag in ld if flag != "-no_fixup_chains"] + [
        "-dylib", "-compatibility_version", "1.0.0", "-current_version", "1.0.0"]
    def link_leaf(*flags):
        subprocess.run(dylib + ["-install_name", provider, "-o", leaf,
                                build / "libsystem.o", *flags], check=True)
    link_leaf()
    subprocess.run(dylib + ["-install_name", run["LIBSYS"], "-o", umbrella,
                            "-reexport_library", leaf], check=True)
    images = [(run["MAIN"], str(main)), (run["LIBSYS"], str(umbrella)),
              (run["FIX"], str(lib)), (provider, str(leaf))]
    for label, slides in run["SLIDES"].items():
        base = slides["fix"] + 0x100000
        flags = opts + ["--slide", f"{provider}={base:#x}"]
        dest = out / ("provider-" + label)
        rc, result, err = run["tstart"](str(dest), signed, slides, extra=flags, images=images)
        if rc:
            raise RuntimeError((result, err))
        symbols = subprocess.check_output(["llvm-nm", "-gU", leaf], text=True)
        offset, = [int(row.split()[0], 16) for row in symbols.splitlines() if row.endswith(" _exit")]
        if int(result["exit_pc"], 16) != base + offset:
            raise RuntimeError(result)
        serial = run["qemu"](str(dest), files["kernel.elf"], 10)
        if "C05 K EXIT status=37 via=libSystem" not in serial:
            raise RuntimeError(serial[-500:])
        print("PASS re-exported exit", label)
    def reject_exit(name, inputs, reason):
        dest = out / name
        rc, result, err = run["tstart"](str(dest), signed, slides, extra=flags, images=inputs)
        if rc != 1 or reason not in result.get("detail", "") or (dest / "launch.bin").exists():
            raise RuntimeError((name, result, err))
        print("PASS refused", name)
    reject_exit("absent-provider", images[:-1], "MissingDylib")
    # __exit remains exported and must never substitute for _exit.
    link_leaf("-unexported_symbol", "_exit")
    reject_exit("absent-exit", images, "NoSuchSymbol")
    # Export _exit from writable data while leaving __exit in executable text.
    asm = (root.parent / "libsystem/src/libsystem.S").read_text()
    asm = asm.replace("\n_exit:\n", "\n") + "\n.data\n.p2align 3\n_exit:\n.quad 0\n"
    obj = out / "data-exit.o"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-x", "assembler-with-cpp",
                    "-c", "-", "-o", obj], input=asm, text=True, check=True)
    subprocess.run(dylib + ["-install_name", provider, "-o", leaf, obj], check=True)
    reject_exit("data-exit", images, "NoSuchSymbol")
    # A normal dependency can satisfy its own binds but cannot lend
    # arbitrary exports to the umbrella. An unrelated loaded provider
    # with the right symbol must not rescue the hidden _exit.
    other = "/usr/lib/system/libother.dylib"
    decoy = out / "other"
    subprocess.run(dylib + ["-install_name", other, "-o", decoy, build / "libsystem.o"], check=True)
    link_leaf("-unexported_symbol", "_exit")
    subprocess.run(dylib + ["-install_name", run["LIBSYS"], "-o", umbrella,
                            "-reexport_library", leaf, "-needed_library", decoy], check=True)
    flags = flags + ["--slide", f"{other}={base+0x100000:#x}"]
    reject_exit("unrelated-exit", images + [(other, str(decoy))], "NoSuchSymbol")

    # Both K10 frames are readable, read-only and non-executable at EL0.
    sample = out / "sample-build"
    sample.mkdir()
    subprocess.run(["env", "C05_SAMPLE_FILES=1", "sh", root / "harness/build.sh", sample], check=True)
    uart = out / "serial-build"
    uart.mkdir()
    subprocess.run(["env", "C05_SERIAL_STDIN=1", "C05_SAMPLE_FILES=1",
                    "sh", root / "harness/build.sh", uart], check=True)
    child = out / "child-build"
    child.mkdir()
    subprocess.run(["env", "C05_SINGLE_CHILD=1", "C05_SAMPLE_FILES=1",
                    "sh", root / "harness/build.sh", child], check=True)
    large = out / "large-8192"
    desc = large / "launch.bin"
    data = bytearray(desc.read_bytes())
    struct.pack_into("<Q", data, 40, 8192)
    desc.write_bytes(data)
    serial = run["qemu"](str(large), str(child / "kernel.elf"), 10)
    if "C05 K PANIC large launch overlaps child memory" not in serial or "C05 K ENTER" in serial:
        raise RuntimeError(serial[-500:])
    struct.pack_into("<Q", data, 48, 0)
    desc.write_bytes(data)
    serial = run["qemu"](str(large), files["kernel.elf"], 10)
    if "C05 K PANIC bad large launch" not in serial or "C05 K ENTER" in serial:
        raise RuntimeError(serial[-500:])
    print("PASS refused child and unverified large layouts")
    probe = out / "commpage"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-c", root / "fixtures/commpage.c",
                    "-o", obj], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", probe, obj,
                         files["libSystem.B.dylib"]], check=True)
    inputs = dict(files, c05prog=str(probe))
    if os.environ.get("C05_TEST_DISK") == "1":
        kernel = out / "disk-build"
        kernel.mkdir()
        subprocess.run(["env", "C05_EXT2=1", "sh", root / "harness/build.sh", kernel], check=True)
        seed = out / "seed"
        seed.mkdir()
        (seed / "original").write_bytes(b"longer contents")
        (seed / "neighbor").write_bytes(b"unchanged")
        image = out / "disk.img"
        subprocess.run(["mke2fs", "-q", "-F", "-t", "ext2", "-O", "none,filetype",
                        "-b", "4096", "-I", "256", "-d", seed, image, "2048"], check=True)
        for mode, label in [("D", "s1"), ("R", "s2")]:
            dest = out / ("disk-" + label)
            rc, result, err = run["tstart"](str(dest), inputs, run["SLIDES"][label],
                                           extra=opts, args=[run["MAIN"], mode])
            if rc:
                raise RuntimeError((result, err))
            if mode == "D":
                absent = run["qemu"](str(dest), str(kernel / "kernel.elf"), 10)
                if "C05 K PANIC ext2 mount failed" not in absent or "C05 K ENTER" in absent:
                    raise RuntimeError(absent[-1000:])
            before = image.read_bytes()
            serial = run["qemu"](str(dest), str(kernel / "kernel.elf"), 10, disk=image)
            if (serial.count("C05 K ext2 saved") != 1 or "el1_traps=0" not in serial
                    or "C05 K EXIT status=37 via=libSystem" not in serial):
                raise RuntimeError(serial[-1000:])
            subprocess.run(["e2fsck", "-fn", image], check=True)
            large = b"".join(bytes([65+i])*1024 for i in range(32))
            for name, expected in [("large", large), ("neighbor", b"unchanged"), ("new", b"persisted"), ("original", b"ok")]:
                if subprocess.check_output(["debugfs", "-R", "cat /" + name, image]) != expected:
                    raise RuntimeError(name)
            if mode == "R" and before != image.read_bytes():
                raise RuntimeError("readback changed disk")
            print("PASS ext2 shell profile", label)
    pack = runpy.run_path(str(root / "tools/execpack.py"))["pack"]
    registry = out / "registry-build"
    dual = out / "dual-build"
    for profile, extra_env in [(registry, []), (dual, [
            "C05_BOOTSTRAP_SECOND_SERVICE=com.apple.coreservices.launchservicesd"])]:
        profile.mkdir()
        subprocess.run(["env", "-u", "C05_BOOTSTRAP_SECOND_SERVICE",
                        "C05_BOOTSTRAP_SERVICE=com.apple.coreservices.launchservicesd.mach",
                        *extra_env, "sh", root / "harness/build.sh", profile], check=True)
    for label, slides in run["SLIDES"].items():
        catalog = out / ("catalog-" + label)
        pack(catalog, [out / label])
        dest = out / ("exec-" + label)
        rc, result, err = run["tstart"](str(dest), inputs, slides, extra=opts,
                                       args=[run["MAIN"], "v"])
        if rc:
            raise RuntimeError((result, err))
        serial = run["qemu"](str(dest), str(child / "kernel.elf"), 10, catalog=catalog)
        if (serial.count("argv[0]=new-name\n") != 2 or serial.count("env=NEW=value\n") != 2
                or "argv[1]=first\n" not in serial or "argv[1]=second\n" not in serial
                or "C05 K EXIT status=37 via=libSystem" not in serial):
            raise RuntimeError(serial[-2000:])
        print("PASS fork exec wait twice", label)
        dest = out / ("stream-" + label)
        rc, result, err = run["tstart"](str(dest), inputs, slides, extra=opts,
                                       args=[run["MAIN"], "S"])
        if rc:
            raise RuntimeError((result, err))
        pack(catalog, [dest])
        serial = run["qemu"](str(dest), str(child / "kernel.elf"), 10, catalog=catalog)
        if "C05 K EXIT status=37 via=libSystem" not in serial or "el1_traps=0" not in serial:
            raise RuntimeError(serial[-2000:])
        print("PASS 128 MiB aligned VM regions, 32 KiB pipe, WNOHANG, nonblocking and broken reader", label)
        for mode, cases in [("B", [(child, 54), (registry, 37)]),
                            ("X", [(registry, 64), (dual, 37)])]:
            dest = out / ("bootstrap-" + mode + label)
            rc, result, err = run["tstart"](str(dest), inputs, slides, extra=opts,
                                           args=[run["MAIN"], mode])
            if rc:
                raise RuntimeError((result, err))
            pack(catalog, [dest])
            for boot_kernel, status in cases:
                serial = run["qemu"](str(dest), str(boot_kernel / "kernel.elf"), 10, catalog=catalog)
                if f"C05 K EXIT status={status} via=libSystem" not in serial or "el1_traps=0" not in serial:
                    raise RuntimeError((mode, boot_kernel, serial[-2000:]))
            print("PASS bootstrap omission, check-in, queued delivery and death", mode, label)
        for mode, ec, far in [("h", None, None), ("b", None, None), ("a", None, None), ("g", None, None), ("s", None, None), ("i", None, None), ("c", None, None), ("n", None, None), ("f", None, None), ("o", None, None), ("p", None, None), ("e", None, None), ("w", "24", "fffffc100"),
                              ("r", "24", "fffff4025"), ("x", "20", "fffffc000"),
                              ("y", "20", "fffff4000"),
                              ("t", None, None), ("z", "20", "7fffffe000e0")]:
            dest = out / ("comm-" + label + mode)
            rc, result, err = run["tstart"](str(dest), inputs, slides, extra=opts,
                                           args=[run["MAIN"], mode])
            if rc:
                raise RuntimeError((result, err))
            kernel = str(sample / "kernel.elf") if mode == "f" else files["kernel.elf"]
            if mode == "b":
                disabled = run["qemu"](str(dest), str(sample / "kernel.elf"), 10)
                if "C05 K EXIT status=133 via=libSystem" not in disabled:
                    raise RuntimeError(("unexpected fork in default kernel", disabled[-500:]))
                kernel = str(child / "kernel.elf")
            rtc = "2024-01-01T00:00:00" if mode == "c" else None
            if mode == "i":
                serial = run["qemu"](str(dest), str(uart / "kernel.elf"), 10, serial_input=b"a\n")
            else:
                serial = run["qemu"](str(dest), kernel, 10, rtc_base=rtc)
            if mode == "f" and serial.count("from rung five\n") != 1:
                raise RuntimeError((label, mode, serial[-500:]))
            if mode == "o" and serial.count("C05-out:err\n") != 2:
                raise RuntimeError((label, mode, serial[-500:]))
            if ec is None:
                passed = "C05 K EXIT status=37 via=libSystem" in serial
            else:
                iss = "4f" if ec == "24" else "f"
                passed = (f"C05 K FAULT ec=0x{ec} iss=0x{iss} " in serial
                          and f"far=0x{far} " in serial)
            if not passed:
                raise RuntimeError((label, mode, serial[-500:]))
            print("PASS startup probe", label, mode)
            if mode == "g":
                desc = dest / "launch.bin"
                data = bytearray(desc.read_bytes())
                struct.pack_into("<Q", data, 11 * 8, 7301)
                desc.write_bytes(data)
                serial = run["qemu"](str(dest), kernel, 10)
                if "C05 K EXIT status=37 via=libSystem" not in serial:
                    raise RuntimeError(("group must follow launch PID", serial[-500:]))
                print("PASS alternate group leader", label)
            if mode == "s":
                desc = dest / "launch.bin"
                data = bytearray(desc.read_bytes())
                if struct.unpack_from("<Q", data, 15 * 8)[0] != 0x22020201:
                    raise RuntimeError("wrong linker-signed K08 status")
                struct.pack_into("<Q", data, 15 * 8, 0)
                desc.write_bytes(data)
                serial = run["qemu"](str(dest), kernel, 10)
                if "C05 K EXIT status=126 via=libSystem" not in serial:
                    raise RuntimeError(("missing status must return ENOSYS", serial[-500:]))
                print("PASS missing signing status unavailable", label)
            if mode == "t":
                desc = dest / "launch.bin"
                data = bytearray(desc.read_bytes())
                tsd, = struct.unpack_from("<Q", data, 14 * 8)
                if tsd != 0x7fffffe000e0:
                    raise RuntimeError(("wrong TSD offset", tsd))
                bad = data.copy()
                struct.pack_into("<Q", bad, 14 * 8, tsd - 0xe0)
                desc.write_bytes(bad)
                serial = run["qemu"](str(dest), files["kernel.elf"], 10)
                if "C05 K PANIC invalid TSD address" not in serial or "K ENTER" in serial:
                    raise RuntimeError(("accepted missing pthread header", serial[-500:]))
                print("PASS refused old TSD placement", label)
                data[6 * 8] &= ~4
                desc.write_bytes(data)
                serial = run["qemu"](str(dest), files["kernel.elf"], 10)
                if "C05 K EXIT status=86 via=libSystem" not in serial:
                    raise RuntimeError(("absent TSD", serial[-500:]))
                print("PASS detected missing TPIDRRO_EL0", label)
            if mode == "p":
                # Negative control on the temporary harness descriptor only.
                desc = dest / "launch.bin"
                data = bytearray(desc.read_bytes())
                data[6 * 8] &= ~2
                desc.write_bytes(data)
                serial = run["qemu"](str(dest), files["kernel.elf"], 10)
                if "ec=0x24 iss=0x6 " not in serial or "far=0xfffffc100 " not in serial:
                    raise RuntimeError(("missing commpage", serial[-500:]))
                print("PASS absent commpage translation fault", label)
    large_exec(out, inputs, opts, pack, dual)
    peer_exec(out, inputs, opts, pack, out / "large-listener")
    slides = dict(slides, handoff=0xfffffc000)
    reject("commpage-overlap", inputs, opts, "commpage nesting overlap")
    slides = dict(slides, handoff=0x7fffffe00000)
    reject("tsd-overlap", inputs, opts, "initial TSD")
    slides = dict(slides, handoff=0x120000000)
    reject("vm-arena-overlap", inputs, opts, "Mach VM arena overlap")
    slides = dict(slides, handoff=0x121ffc000)
    reject("vm-arena-last-page", inputs, opts, "Mach VM arena overlap")

    subprocess.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-c", root / "fixtures/rpc.c",
                    "-o", obj], check=True)
    subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", probe, obj,
                         files["libSystem.B.dylib"]], check=True)
    for label, slides in run["SLIDES"].items():
        # Force the large descriptor, keeping the high stack below the TSD.
        wide = dict(slides, stack_top=min(slides["stack_top"], 0x7ffff0000000))
        expanded = opts + ["--large-store", "--stack-size", "0x2000000"]
        slides = dict(wide, handoff=0x12fffc000)
        reject("wide-overlap-" + label, inputs, expanded, "Mach VM arena overlap")
        slides = dict(wide, handoff=0x13fffc000)
        reject("wide-last-" + label, inputs, expanded, "Mach VM arena overlap")
        slides = run["SLIDES"][label]
        for mode in ("s", "w", "z", "m"):
            dest = out / ("sparse-" + label + mode)
            rc, result, err = run["tstart"](str(dest), inputs, wide,
                                           extra=opts if mode == "s" else expanded,
                                           args=[run["MAIN"], mode])
            if rc:
                raise RuntimeError((result, err))
            serial = run["qemu"](str(dest), files["kernel.elf"], 15)
            expected = "C05 K EXIT status=37 via=libSystem"
            if mode == "z":
                expected = "C05 K FAULT ec=0x24 iss=0x47"
                if "far=0x12a000000" not in serial:
                    raise RuntimeError((label, mode, serial[-500:]))
            if expected not in serial or "el1_traps=0" not in serial:
                raise RuntimeError((label, mode, serial[-500:]))
            print("PASS sparse arena", label, mode)
        for mode, expected in [("f", "C05 K FAULT ec=0x24 iss=0x4f "),
                               ("g", "C05 K FAULT ec=0x24 iss=0x4f "),
                               ("m", "C05 K EXIT status=37 via=libSystem"),
                               ("b", "C05 K EXIT status=37 via=libSystem"),
                               ("p", "C05 K EXIT status=37 via=libSystem"),
                               ("x", "ec=0x20 iss=0xf elr=0x120000000 far=0x120000000"),
                               ("r", "far=0x120000000"),
                               ("n", "far=0x120004000"),
                               ("d", "far=0x120000000"),
                               ("v", "far=0x120000000"),
                               ("u", "far=0x120010000")]:
            dest = out / ("rpc-" + label + mode)
            rc, result, err = run["tstart"](str(dest), inputs, slides, extra=opts,
                                           args=[run["MAIN"], mode])
            if rc:
                raise RuntimeError((result, err))
            kernel = str(child / "kernel.elf") if mode == "b" else files["kernel.elf"]
            serial = run["qemu"](str(dest), kernel, 10)
            if expected not in serial:
                raise RuntimeError((label, mode, serial[-500:]))
            if mode in ("d", "v") and "C05 K FAULT ec=0x24 iss=0x7 " not in serial:
                raise RuntimeError((mode, serial[-500:]))
            if mode in ("r", "n"):
                iss = "4f" if mode == "r" else "f"
                if f"C05 K FAULT ec=0x24 iss=0x{iss} " not in serial:
                    raise RuntimeError((mode, serial[-500:]))
            if mode == "p":
                seeded = run["qemu"](str(dest), str(sample / "kernel.elf"), 10)
                if expected not in seeded:
                    raise RuntimeError(("sample RPC", label, seeded[-500:]))
                print("PASS sample task RPC", label)
            print("PASS task RPC", label, mode)

    provider = "/usr/lib/system/libdyld.dylib"
    cc = ["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
          "-fno-stack-protector", "-c", root / "fixtures/lookup.c"]
    subprocess.run(cc + ["-o", out / "client.o"], check=True)
    # A competing store path must never redirect the sealed image closure.
    alternate = out / "alternate.dylib"
    alternate.write_bytes(b"invalid alternate library")
    for initial in range(8):
        if initial == 2:
            subprocess.run(cc + ["-DGLOBALS", "-o", out / "client.o"], check=True)
        subprocess.run(cc + ["-DPROVIDER", f"-DINITIAL={initial}", "-o", obj], check=True)
        # Resolve direct exports from classic dyld info and a separate exports trie.
        provider_ld = ["-fixup_chains" if initial == 2 and flag == "-no_fixup_chains" else flag
                       for flag in ld]
        subprocess.run(provider_ld + ["-dylib", "-install_name", provider,
                                      "-compatibility_version", "1.0.0", "-current_version",
                                      "1.0.0", "-o", lib, obj, files["libSystem.B.dylib"]], check=True)
        subprocess.run(ld + ["-pagezero_size", "0x4000", "-o", main, out / "client.o",
                             files["libSystem.B.dylib"], lib], check=True)
        images = [(run["MAIN"], str(main)), (run["LIBSYS"], files["libSystem.B.dylib"]),
                  (provider, str(lib)), ("/alternate/libdyld.dylib", str(alternate))]
        for label, slides in run["SLIDES"].items():
            dest = out / f"lookup-{label}-{initial}"
            rc, result, err = run["tstart"](str(dest), files, slides, images=images,
                interp=[(run["DYLD"], str(build / "dyld-lookup"))],
                args=["alias", *run["ARGS"][1:]] if initial == 0 else run["ARGS"],
                extra=opts + ["--slide", f"{provider}={slides['fix']:#x}",
                              "--env", "DYLD_LIBRARY_PATH=/alternate"])
            if initial in (3, 4, 6, 7):
                if rc != 1 or "invalid libdyld lookup metadata" not in result.get("detail", ""):
                    raise RuntimeError((result, err))
                print("PASS refused invalid program variables", label, initial)
                continue
            if initial == 1:
                if rc != 1 or "occupied libdyld lookup slot" not in result.get("detail", ""):
                    raise RuntimeError((result, err))
                print("PASS refused occupied libdyld slot", label)
                continue
            if rc:
                raise RuntimeError((result, err))
            serial = run["qemu"](str(dest), files["kernel.elf"], 10)
            if "C05 K EXIT status=37 via=libSystem" not in serial:
                raise RuntimeError((label, serial[-500:]))
            if initial in (2, 5):
                print("PASS program variables shared by constructor and main", label, initial)
                continue
            print("PASS libdyld lookup before constructors", label)
            # Corrupt only the final handoff path in this disposable snapshot.
            ram = dest / "ram.bin"
            data = bytearray(ram.read_bytes())
            paths = b"".join(p.encode() + b"\0" for p, _ in images[:3])
            headers = [i for i in range(0, len(data), 0x4000) if data[i:i+4] == b"TSH0"]
            header, = headers
            end = header + struct.unpack_from("<I", data, header + 8)[0]
            if data[end-len(paths):end] != paths:
                raise RuntimeError("unexpected handoff paths")
            # The provider initializes before the executable. No event
            # may name an image outside the verified table or run past main.
            event = end - len(paths) - 7
            if data[event:event+2] != bytes([2, 2]) or data[event+4] != 0:
                raise RuntimeError("unexpected Objective-C schedule")
            for field in (event + 1, event + 2, event + 3):
                invalid = data.copy()
                invalid[field] = 255
                ram.write_bytes(invalid)
                serial = run["qemu"](str(dest), files["kernel.elf"], 10)
                if "C05 K EXIT status=101 via=other" not in serial:
                    raise RuntimeError((label, serial[-500:]))
            print("PASS refused invalid Objective-C image and initializer index", label)
            data[end-2] ^= 1
            ram.write_bytes(data)
            serial = run["qemu"](str(dest), files["kernel.elf"], 10)
            if "C05 K EXIT status=103 via=other" not in serial:
                raise RuntimeError((label, serial[-500:]))
            print("PASS refused unlisted lookup path", label)
