"""Trace a fresh verified C05 launch without modifying the guest or its images."""
# Original Apache-2.0 tooling. Layout from src/bin/tstart.rs and guest/start.c.
import argparse
import json
from pathlib import Path
import re
import runpy
import struct
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
runner = runpy.run_path(str(root / "tools/run.py"))


def targets(out, launch):
    """Read the actual handoff and indirect call sites from the staged 16K pages."""
    desc = (out / "launch.bin").read_bytes()
    header = struct.unpack_from("<16Q", desc)
    if (desc[:8] != b"TLAUNCH0" or header[6] != 6 or header[12] != runner["RAM_PA"]
            or not launch.get("k08_main_slots") or not launch.get("k08_main_text_bytes")):
        raise ValueError("expected verified C05 launch with initial thread and default RAM")
    pages = {va: pa - header[12] for va, pa, _ in struct.iter_unpack("<QQQ", desc[128:])}
    returns = set()
    with (out / "ram.bin").open("rb") as ram:
        ram.seek(pages[header[3]])
        handoff = ram.read(128)
        if handoff[:4] != b"TSH0":
            raise ValueError("unexpected handoff")
        main = struct.unpack_from("<Q", handoff, 32)[0]
        for region in launch["regions"]:
            if region["name"] != "dyld:__TEXT" or region["perm"] != 5:
                continue
            base = int(region["va"], 16)
            for va in range(base, base + int(region["len"], 16), 16384):
                ram.seek(pages[va])
                for i, (word,) in enumerate(struct.iter_unpack("<I", ram.read(16384))):
                    # A64 BLR Xn. Confirm each return against the observed X30.
                    if word & 0xfffffc1f == 0xd63f0000:
                        returns.add(va + 4*i + 4)
    return main, returns


def events(path):
    pc = None
    with path.open() as log:
        for line in log:
            if "PC=" in line:
                pc = int(line.split("PC=")[1].split()[0], 16)
            if pc is not None and "X30=" in line:
                yield pc, int(line.split("X30=")[1].split()[0], 16)
                pc = None


def diagnose(launch, main, returns, calls, serial):
    def location(pc):
        for r in launch["regions"]:
            offset = pc - int(r["va"], 16)
            if 0 <= offset < int(r["len"], 16):
                return f"{r['name']}+{offset:#x}"
        return hex(pc)

    inits = [int(pc, 16) for _, pc in launch["inits"]]
    completed, active, entered = 0, None, False
    result = {"planned": len(inits), "entries": []}
    for pc, lr in calls:
        if active is not None and pc == active:
            completed += 1
            active = None
        elif pc == main and lr in returns:
            entered = True
            break
        elif pc in inits and lr in returns:
            if active is not None or completed >= len(inits) or pc != inits[completed]:
                result["unexpected_entry"] = location(pc)
                break
            result["entries"].append(location(pc))
            active = lr
    result.update(returned=completed, main_entered=entered)
    if active is not None:
        result["unreturned"] = location(inits[completed])
    elif completed < len(inits):
        result["next_expected"] = location(inits[completed])
    for line in serial.splitlines():
        if line.startswith(("C05 K FAULT ", "C05 K PANIC ", "C05 K EXIT ", "C05 HOST TIMEOUT")):
            result["stop"] = line
            for field, value in re.findall(r"(elr|far)=(0x[0-9a-f]+)", line):
                result[field] = location(int(value, 16))
            break
    return result


def trace(out, kernel, timeout, catalog=None):
    launch = json.loads((out / "launch.json").read_text())
    main, returns = targets(out, launch)
    pcs = returns | {main, int(launch["entry"]["pc"], 16)}
    pcs.update(int(pc, 16) for _, pc in launch["inits"])
    serial = runner["qemu"](str(out), str(kernel), timeout, sorted(pcs), catalog=catalog)
    report = diagnose(launch, main, returns, events(out / "calls.log"), serial)
    (out / "startup.json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def require_signed_images(args):
    # C05 allows unsigned dependencies. Require LC_CODE_SIGNATURE here,
    # leaving all signature validation to the normal K08 path.
    options = iter(args)
    for key in options:
        if key == "--large-store":
            continue
        if key in ("--out", "--fp-off", "--mutate"):
            raise ValueError(f"unsupported launch option {key}")
        value = next(options, None)
        if value is None:
            raise ValueError(f"missing value for {key}")
        if key != "--image":
            continue
        name, path = value.split("=", 1)
        with open(path, "rb") as image:
            header = image.read(32)
            count, size = struct.unpack_from("<II", header, 16)
            end = 32 + size
            for _ in range(count):
                pos = image.tell()
                cmd, length = struct.unpack("<II", image.read(8))
                if length < 8 or pos + length > end:
                    raise ValueError(f"invalid load command in {name}")
                if cmd == 0x1d and length == 16:
                    break
                image.seek(pos + length)
            else:
                raise ValueError(f"missing signature command in {name}")


def cli():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--timeout", type=int, default=30)
    parser.add_argument("--catalog")
    parser.add_argument("kernel")
    parser.add_argument("out", type=Path, help="fresh launch directory")
    parser.add_argument("args", nargs=argparse.REMAINDER, help="tstart image and layout options")
    a = parser.parse_args()
    if a.out.exists():
        parser.error("supply one fresh output path")
    try:
        require_signed_images(a.args)
    except (ValueError, OSError, struct.error) as error:
        print(json.dumps({"status": "fail", "detail": str(error)}))
        return 1
    p = subprocess.run([root / "target/debug/tstart", "--aliases", "--verify-signatures",
                        "--out", a.out, *a.args], stdout=subprocess.PIPE)
    if p.returncode:
        sys.stdout.buffer.write(p.stdout)
        return p.returncode
    report = trace(a.out, a.kernel, a.timeout, a.catalog)
    print(json.dumps(report))
    return int(not (report["main_entered"] and report["returned"] == report["planned"]
                    and report.get("stop", "").startswith("C05 K EXIT ")))


if __name__ == "__main__":
    sys.exit(cli())
