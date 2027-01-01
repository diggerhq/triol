#!/usr/bin/env python3
"""Fetch the pinned open fonts into a cache, verify sha256, install into a font dir.

usage: fetch_fonts.py <cache-dir> <font-dir>
Nothing here is committed; archives are read with tarfile/zipfile by member name only."""
import hashlib, io, json, os, sys, tarfile, urllib.request, zipfile

def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()

def main():
    cache, out = sys.argv[1], sys.argv[2]
    os.makedirs(cache, exist_ok=True)
    os.makedirs(out, exist_ok=True)
    spec = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fonts.json")))
    for f in spec["fonts"]:
        name = f.get("file") or f["archive"]
        path = os.path.join(cache, name)
        if not (os.path.exists(path) and sha(path) == f["sha256"]):
            req = urllib.request.Request(f["url"], headers={"User-Agent": "tirol-ct-tests"})
            with urllib.request.urlopen(req, timeout=300) as r, open(path + ".part", "wb") as w:
                w.write(r.read())
            os.replace(path + ".part", path)
        got = sha(path)
        if got != f["sha256"]:
            sys.exit(f"sha256 mismatch for {name}: {got}")
        if "file" in f:
            data = {f["file"]: open(path, "rb").read()}
        elif name.endswith(".zip"):
            z = zipfile.ZipFile(path)
            data = {dst: z.read(src) for src, dst in f["members"].items()}
        else:
            t = tarfile.open(path)
            data = {dst: t.extractfile(src).read() for src, dst in f["members"].items()}
        for dst, b in data.items():
            with open(os.path.join(out, os.path.basename(dst)), "wb") as w:
                w.write(b)
    print(f"fonts ok: {len(os.listdir(out))} files in {out}")

main()
