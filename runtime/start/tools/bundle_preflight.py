# SPDX-License-Identifier: Apache-2.0
"""Host-only refusal tests. Read the pinned release locally, never change it."""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
launcher = root / "target/release/tstart"
thin, app, dylib = map(Path, sys.argv[1:])
info = Path("Contents/Info.plist")
resources = Path("Contents/_CodeSignature/CodeResources")
flags = ["--aliases", "--verify-signatures", "--large-store", "--cpu-frames"]


def pinned(path, digest):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"unexpected test input {path.name}")
    return data


def reject(name, expected, image=None, options=flags, status=1, extra=()):
    dest = scratch / name
    result = subprocess.run([launcher, *options, "--main", "/bin/app", "--image",
                             f"/bin/app={image or thin}", "--bundle-root", bundle,
                             *extra, "--out", dest], text=True, capture_output=True)
    if result.returncode != status or dest.exists():
        raise RuntimeError((name, result.returncode, result.stdout, result.stderr))
    detail = json.loads(result.stdout)["detail"] if status == 1 else result.stderr
    if expected not in detail:
        raise RuntimeError((name, expected, detail))
    print("PASS", name, expected)


def primary_hash_table(data):
    # Read offsets only from the pinned thin fixture. Never write to the input.
    cmd = 32
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        kind, size = struct.unpack_from("<II", data, cmd)
        if kind == 0x1d:
            sb = struct.unpack_from("<I", data, cmd + 8)[0]
            for i in range(struct.unpack_from(">I", data, sb + 8)[0]):
                slot, offset = struct.unpack_from(">II", data, sb + 12 + 8*i)
                if slot == 0:
                    cd = sb + offset
                    return cd + struct.unpack_from(">I", data, cd + 16)[0], data[cd + 36]
        cmd += size
    raise ValueError("missing primary CodeDirectory")


original = pinned(thin, "45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80")
plist = pinned(app / info, "c504ab7ca095bdd2d7ad3c34fc8a3740c82913b655d1e78ababb61eddf7e0d96")
seal = pinned(app / resources, "ab6e01b01c5da17ac3977aa4988c9f2806a6cadd1f54966fce42368c4a02c59a")
exe = Path("Contents/MacOS/ghostty")
fat = pinned(app / exe, "4b30ac9b049cdf9eb75b6d8c7764856c2b882de97c688dce8a1b80916b55271b")
pinned(dylib, "88509b64a869e45bc02ffea26219caf3824c0003356cd0f8d0bb9798480b9148")
with tempfile.TemporaryDirectory() as tmp:
    scratch = Path(tmp)
    bundle = scratch / "test.app"
    (bundle / resources).parent.mkdir(parents=True)
    executable = bundle / exe
    executable.parent.mkdir(parents=True)
    reject("ordinary", "requires --cpu-frames", options=flags[:-1], status=2)
    reject("unverified", "requires --verify-signatures: --large-store", options=flags[:1] + flags[2:], status=2)
    reject("absent-info", "missing or invalid Info.plist")
    (bundle / info).write_bytes(plist)
    reject("absent-resources", "missing or invalid CodeResources")
    (bundle / resources).write_bytes(seal)
    reject("absent-executable", "missing or invalid bundle executable")
    executable.write_bytes(fat[:64])
    reject("truncated", "invalid bundle ARM64 selection")
    executable.write_bytes(fat)
    reject("duplicate-main", "duplicate --main", extra=("--main", "/other"), status=2)
    reject("duplicate-input", "duplicate path", extra=("--image", f"/bin/app={thin}"))
    reject("wrong-kind", "bundle executable missing", image=dylib)
    denied = "CMS trust, bundle seal and entitlement policy unavailable; unauthenticated 7 paired privacy requests, no grants"
    reject("bound-but-untrusted", denied)
    reject("extra-dependency", denied, extra=("--image", f"/lib={dylib}"))
    changed = bytearray(original)
    changed[0x4000] ^= 1
    executable.write_bytes(changed)
    reject("conflict", "conflicting bundle ARM64 executable")
    executable.write_bytes(original)
    reject("thin", denied)
    table, width = primary_hash_table(original)
    for index, path, content in [(1, info, plist), (3, resources, seal)]:
        why = f"{path.name} special slot mismatch"
        (bundle / path).write_bytes(content + b"\n")
        reject(f"changed-{index}", why)
        (bundle / path).write_bytes(content)
        bad = bytearray(original)
        bad[table-index*width:table-(index-1)*width] = bytes(width)
        copy = scratch / f"blank-{index}"
        copy.write_bytes(bad)
        executable.write_bytes(bad)
        reject(f"zero-slot-{index}", why, copy)
        executable.write_bytes(original)
    bad = bytearray(original)
    bad[table-4*width] ^= 1
    copy = scratch / "unsupported"
    copy.write_bytes(bad)
    executable.write_bytes(bad)
    reject("unknown-slot", "unsupported nonzero special slot", copy)
    bad = bytearray(original)
    bad[0x4000] ^= 1
    copy = scratch / "changed-page"
    copy.write_bytes(bad)
    executable.write_bytes(bad)
    reject("page", "signature preflight denied", copy)
    executable.rename(scratch / "scratch-page")
    executable.symlink_to(thin.resolve())
    reject("outside-symlink", "missing or invalid bundle executable")
