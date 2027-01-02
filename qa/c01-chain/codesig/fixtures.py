"""Generate and independently inspect the two thin arm64 executables."""
import hashlib
import struct
import subprocess
from pathlib import Path


def commands(data):
    magic, cpu, subtype, kind, count, size = struct.unpack_from("<6I", data)
    if (magic, cpu, subtype, kind) != (0xfeedfacf, 0x100000c, 0, 2):
        raise ValueError("expected thin arm64 MH_EXECUTE")
    pos, end = 32, 32 + size
    if end > len(data) or count > 128:
        raise ValueError("invalid command table")
    ids = []
    for _ in range(count):
        if pos + 8 > end:
            raise ValueError("short command header")
        cmd, length = struct.unpack_from("<II", data, pos)
        if length < 8 or length % 8 or pos + length > end:
            raise ValueError("bad cmdsize")
        if cmd == 0x1d:
            if length != 16:
                raise ValueError("bad signature command")
            off, n = struct.unpack_from("<II", data, pos + 8)
            if off < end or not n or off + n > len(data):
                raise ValueError("bad signature range")
        ids.append(cmd)
        pos += length
    if pos != end:
        raise ValueError("unconsumed command bytes")
    return ids


def build(name, flag):
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                    "14.0", "14.0", "-no_uuid", "-fixup_chains",
                    "-pagezero_size", "0x4000", flag, "main.o", "-o", name], check=True)
    if name == "unsigned":
        subprocess.run(["python3", "-I", "runtime/start/tools/round_linkedit.py", name], check=True)
    data = Path(name).read_bytes()
    ids = commands(data)
    print(name, hashlib.sha256(data).hexdigest(), "commands", *map(hex, ids))
    return ids


if __name__ == "__main__":
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-c",
                    Path(__file__).with_name("main.s"), "-o", "main.o"], check=True)
    control = build("unsigned", "-no_adhoc_codesign")
    signed = build("signed", "-adhoc_codesign")
    if signed.count(0x1d) != 1 or [c for c in signed if c != 0x1d] != control:
        raise ValueError("expected only the signed image to add LC_CODE_SIGNATURE")
