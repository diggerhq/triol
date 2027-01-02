"""Offline consistency diagnostic for the pinned DMG. Never authorizes execution."""
import hashlib
import json
import os
import stat
from pathlib import Path
import plistlib
import sys
import tempfile
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
from probe import macho, pinned_main


def require(condition, label):
    if not condition:
        raise ValueError(label)


def digest(data):
    return hashlib.sha256(data).digest()


def be(buf, offset):
    return int.from_bytes(buf.raw(offset, 4), "big")


def signature(arm):
    buf = macho.Buf(arm)
    pos = 32
    commands = []
    for _ in range(buf.u32(16)):
        if buf.u32(pos) == macho.LC_CODE_SIGNATURE:
            commands.append((buf.u32(pos + 8), buf.u32(pos + 12)))
        pos += buf.u32(pos + 4)
    (offset, size), = commands
    outer = macho.Buf(buf.raw(offset, size))
    sig = macho.Buf(outer.raw(0, be(outer, 4)))
    require(be(sig, 0) == 0xFADE0CC0 and be(sig, 8) <= 64, "superblob")
    blobs = {}
    for i in range(be(sig, 8)):
        key, start = be(sig, 12 + 8 * i), be(sig, 16 + 8 * i)
        require(key not in blobs, "duplicate slot")
        blobs[key] = sig.raw(start, be(sig, start + 4))
    cd = macho.Buf(blobs[0])
    require(be(cd, 0) == 0xFADE0C02 and cd.raw(36, 2) == bytes([32, 2]), "SHA256")
    hashes, count, limit = be(cd, 16), be(cd, 28), be(cd, 32)
    page = 1 << cd.u8(39)
    require(limit == offset and count == (limit + page - 1) // page, "coverage")
    for i in range(count):
        data = arm[i * page:min(limit, (i + 1) * page)]
        require(digest(data) == cd.raw(hashes + 32 * i, 32), f"page {i}")
    return cd, blobs


def inventory(app, framework):
    # Walk without following aliases. Only Sparkle's six release aliases exist.
    bundle = framework.parent.parent
    aliases = {bundle / name: f"Versions/Current/{name}" for name in
               ("Sparkle", "Updater.app", "Resources", "Autoupdate", "XPCServices")}
    aliases[framework.parent / "Current"] = "B"
    require(stat.S_ISDIR(app.lstat().st_mode), "bundle directory")
    pending = [app]
    files = set()
    while pending:
        for path in pending.pop().iterdir():
            mode = path.lstat().st_mode
            if stat.S_ISLNK(mode):
                require(aliases.pop(path, None) == os.readlink(path), "unexpected alias")
            elif stat.S_ISDIR(mode):
                pending.append(path)
            else:
                require(stat.S_ISREG(mode), "unexpected file type")
                files.add(path)
    require(not aliases, "missing alias")
    return files


def audit(app, main):
    # Explicit inventory for this release. Do not discover code by executing it.
    root = app / "Contents"
    framework = root / "Frameworks/Sparkle.framework/Versions/B"
    rows = [
        (root, None, None, None),
        (root / "PlugIns/DockTilePlugin.plugin/Contents", "MacOS/DockTilePlugin",
         root, "PlugIns/DockTilePlugin.plugin"),
        (framework, "Sparkle", root, "Frameworks/Sparkle.framework"),
        (framework, "Autoupdate", framework, "Autoupdate"),
        (framework / "Updater.app/Contents", "MacOS/Updater", framework, "Updater.app"),
    ]
    for name in ("Installer", "Downloader"):
        key = f"XPCServices/{name}.xpc"
        rows.append((framework / key / "Contents", f"MacOS/{name}", framework, key))

    files = inventory(app, framework)

    def consume(path):
        require(path in files, f"missing or repeated file {path}")
        files.remove(path)
        return path.read_bytes()

    for base in (root, framework / "Updater.app/Contents"):
        require(consume(base / "PkgInfo") == b"APPL????", "PkgInfo")
    nested = {}
    resources = pages = 0
    for base, exe, parent, key in rows:
        data = consume(base / (exe or "MacOS/ghostty"))
        (_, _, start, size), _ = macho.pick_arm64(data)
        arm = data[start:start + size]
        if not exe:
            require(arm == main, "main changed")
        cd, blobs = signature(arm)
        pages += be(cd, 28)
        if key:
            require(nested.pop((parent, key)) == digest(blobs[0])[:20], key)
        if exe != "Autoupdate":
            info = "Resources/Info.plist" if base == framework else "Info.plist"
            blobs[1] = consume(base / info)
            blobs[3] = consume(base / "_CodeSignature/CodeResources")
            for path, entry in plistlib.loads(blobs[3])["files2"].items():
                target = base / path
                require(target.resolve().is_relative_to(base.resolve()), path)
                if set(entry) == {"cdhash", "requirement"}:
                    nested[base, path] = entry["cdhash"]
                else:
                    # Sparkle also lists its sealed Info.plist in files2.
                    content = blobs[1] if path == info else consume(target)
                    require(set(entry) <= {"hash2", "optional"} and
                            digest(content) == entry["hash2"], path)
                    resources += 1
        for slot in range(1, be(cd, 24) + 1):
            expected = digest(blobs[slot]) if slot in blobs else bytes(32)
            require(expected == cd.raw(be(cd, 16) - slot*32, 32), f"{exe or 'main'} slot {slot}")
    require(not files, "unlisted file")
    require(not nested, "unvisited nested code")
    return dict(images=len(rows), resources=resources, pages=pages)


def controls(app, main):
    # Simulate inconsistent reads in memory only. Never modify the archive.
    root = app / "Contents"
    read = Path.read_bytes
    cases = [
        (root / "PkgInfo", "PkgInfo"),
        (root / "Info.plist", "main slot 1"),
        (root / "PlugIns/DockTilePlugin.plugin/Contents/Resources/Assets.car",
         "Resources/Assets.car"),
    ]
    def rejects(reason, check, *args):
        try:
            check(*args)
        except ValueError as error:
            require(str(error) == reason, str(error))
        else:
            raise ValueError(f"control missed {reason}")

    for target, reason in cases:
        def inconsistent(path):
            data = read(path)
            return data + b"!" if path == target else data

        with patch.object(Path, "read_bytes", inconsistent):
            rejects(reason, audit, app, main)

    original = inventory
    with patch(__name__ + ".inventory", lambda *args: original(*args) | {root / "extra"}):
        rejects("unlisted file", audit, app, main)
    with patch.object(os, "readlink", return_value="../other"):
        rejects("unexpected alias", audit, app, main)
    rejects("page 0", signature, main[:8192] + bytes([main[8192] ^ 1]) + main[8193:])


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        app, main = pinned_main(Path(tmp), False)
        result = audit(app, main)
        require(result == dict(images=7, resources=939, pages=1424), "inventory changed")
        controls(app, main)
        print(json.dumps(result, sort_keys=True))
