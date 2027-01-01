"""Run the self-only check on an authorized local Apple silicon Mac."""

import json
import os
import platform
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path


def require(ok):
    if not ok:
        raise ValueError("unexpected signing profile")


def check_profile(image):
    """Check the thin arm64 probe has a plain ad hoc CD and neither entitlement slot."""
    magic, cpu, _, kind, count, size = struct.unpack_from("<6I", image)
    require((magic, cpu, kind) == (0xFEEDFACF, 0x100000C, 2))
    cursor = 32
    end = cursor + size
    require(end <= len(image))
    signatures = []
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", image, cursor)
        require(length >= 8 and cursor + length <= end)
        if cmd == 0x1D:
            require(length == 16)
            signatures.append(struct.unpack_from("<II", image, cursor + 8))
        cursor += length
    require(cursor == end and len(signatures) == 1)
    offset, length = signatures[0]
    require(offset >= end and offset + length <= len(image))
    blob = image[offset : offset + length]
    magic, total, count = struct.unpack_from(">III", blob)
    require(magic == 0xFADE0CC0 and 12 + count * 8 <= total <= length)
    slots = set()
    for i in range(count):
        slot, pos = struct.unpack_from(">II", blob, 12 + i * 8)
        require(slot not in slots and slot not in (5, 7))
        slots.add(slot)
        require(12 + count * 8 <= pos <= total - 8)
        magic, length = struct.unpack_from(">II", blob, pos)
        require(8 <= length <= total - pos)
        require(magic not in (0xFADE7171, 0xFADE7172))
        if slot == 0:
            require(magic == 0xFADE0C02 and length >= 44)
            require(struct.unpack_from(">I", blob, pos + 12)[0] == 2)
    require(0 in slots)


def facts(output):
    """Accept only bounded numerical observations and the STATUS word."""
    rows = [json.loads(line) for line in output.splitlines()]
    require(
        [(r["op"], r["size"]) for r in rows]
        == [(0, 4), (7, 8), (7, 4096), (16, 8), (16, 4096)]
    )
    fields = {"op", "size", "rc", "errno", "changed", "zero", "head_mask"}
    for row in rows:
        has_flags = row["op"] == 0 and row["rc"] == 0
        require(set(row) == (fields | {"flags"} if has_flags else fields))
        require(all(type(row[k]) is int for k in fields))
        require(0 <= row["zero"] <= row["changed"] <= row["size"])
        require(0 <= row["head_mask"] < 1 << min(8, row["size"]))
        if has_flags:
            require(re.fullmatch("[0-9a-f]{8}", row["flags"]))
    return rows


def run(*args):
    return subprocess.check_output(args, stderr=subprocess.DEVNULL, text=True).strip()


def main():
    if (
        len(sys.argv) != 1
        or sys.platform != "darwin"
        or platform.machine() != "arm64"
        or "CI" in os.environ
        or "GITHUB_ACTIONS" in os.environ
    ):
        sys.exit("Run locally on an authorized arm64 Mac, without arguments.")
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / "self"
        run(
            "/usr/bin/clang",
            "-arch",
            "arm64",
            "-std=c11",
            "-O2",
            Path(__file__).with_name("self.c"),
            "-o",
            exe,
        )
        run("/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", exe)
        run("/usr/bin/codesign", "--verify", "--strict", exe)
        check_profile(exe.read_bytes())
        rows = facts(run(exe))
        print(
            json.dumps(
                {
                    "os": run("/usr/bin/sw_vers", "-productVersion"),
                    "build": run("/usr/bin/sw_vers", "-buildVersion"),
                    "profile": "arm64-adhoc-no-entitlements",
                    "queries": rows,
                },
                separators=(",", ":"),
            )
        )


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        struct.error,
        subprocess.CalledProcessError,
    ):
        sys.exit("Local build, signature verification or self check failed.")
