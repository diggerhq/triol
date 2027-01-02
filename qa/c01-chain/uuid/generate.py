"""Generate C03-1-1 fixtures from the committed C03 synthetic images."""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
UUID = 0x1b


def source(revision):
    return subprocess.check_output(
        ["git", "show", f"{revision}:runtime/linker/fixtures/gen.py"], cwd=ROOT
    )


def append(image, tag, size=24):
    count, length = struct.unpack_from("<II", image, 16)
    start = 32 + length
    if image[start:start + size] != bytes(size):
        raise ValueError("insufficient command padding")
    data = bytearray(image)
    struct.pack_into("<II", data, 16, count + 1, length + size)
    data[start:start + size] = struct.pack("<II", UUID, size) + bytes([tag]) * (size - 8)
    return bytes(data)


def decrease(image, offset, amount):
    data = bytearray(image)
    value, = struct.unpack_from("<I", data, offset)
    struct.pack_into("<I", data, offset, value - amount)
    return bytes(data)


def generate(out, revision):
    with tempfile.TemporaryDirectory() as scratch:
        subprocess.run([sys.executable, "-I", "-", scratch], input=source(revision), check=True)
        base = {p.name: p.read_bytes() for p in (Path(scratch) / "base").iterdir()}
    distinct = {k: append(v, i) for i, (k, v) in enumerate(sorted(base.items()), 1)}
    cases = {}

    def emit(name, files, verdict="image_mismatch", plan=None, edit="none"):
        directory = out / name
        directory.mkdir(parents=True)
        hashes = {}
        for filename, data in files.items():
            (directory / filename).write_bytes(data)
            hashes[filename] = hashlib.sha256(data).hexdigest()
        cases[name] = dict(expected=verdict, plan_from=plan or name, edit=edit, sha256=hashes)

    emit("no_uuid", base, "accept")
    emit("distinct", distinct, "accept")
    # A second command header inside the payload must remain opaque.
    changed = bytearray(distinct["tlink"])
    length, = struct.unpack_from("<I", changed, 20)
    struct.pack_into("<II", changed, 32 + length - 16, UUID, 24)
    emit("changed_payload", dict(distinct, tlink=changed), "accept", "distinct")
    lib = "libtwo.dylib"
    emit("duplicate_uuid", {**distinct, lib: append(distinct[lib], 9)})
    for size in (16, 32):
        emit(f"cmdsize_{size}", dict(distinct, tlink=append(base["tlink"], 3, size)))
    emit("truncated_bound", {**distinct, lib: decrease(distinct[lib], 20, 8)}, plan="distinct")
    emit("wrong_ncmds", dict(distinct, tlink=decrease(distinct["tlink"], 16, 1)), plan="distinct")
    emit("plan_omit", distinct, edit="omit")
    emit("plan_insert", base, edit="insert")
    emit("plan_reorder", distinct, edit="reorder")
    manifest = json.dumps(dict(v=0, cases=cases), sort_keys=True, indent=2)
    (out / "manifest.json").write_text(manifest + "\n", encoding="utf-8")


if __name__ == "__main__":
    generate(Path(sys.argv[1]), "HEAD")
