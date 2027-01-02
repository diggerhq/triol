#!/usr/bin/env python3
"""Fetch L05-5-1's pinned inputs through I01 into a cache directory (never the repo).

  fetch.py CACHE [--offline]

For each spec in imports/: download every listed file from `url`, check its
pinned sha256, stage the tree, then run I01 (policy/imports/imports.py import
--source) into CACHE/i01/third_party/<name>/ so the deny scan, licence scan and
A11 sidecar run exactly as for a committed import. Prints the import dirs.
With --offline the cache must already hold verified files. Exit 0 ok, 1 fail.
"""
import hashlib, json, os, shutil, subprocess, sys, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
SPECS = ["cldr-46-uca.json", "ucd-16.0.0.json", "darling-libc-collate.json"]


def sha256(b):
    return hashlib.sha256(b).hexdigest()


def fetch_spec(spec_path, cache, offline):
    spec = json.load(open(spec_path))
    dest = os.path.join(cache, "i01", "third_party", spec["name"])
    if os.path.isdir(dest) and all(
            os.path.isfile(os.path.join(dest, r)) and
            sha256(open(os.path.join(dest, r), "rb").read()) == h
            for r, h in spec["files"].items()):
        return dest
    if offline:
        raise SystemExit(f"FETCH_OFFLINE: {spec['name']} not in cache {cache}")
    stage = os.path.join(cache, "stage", spec["name"])
    shutil.rmtree(stage, ignore_errors=True)
    for rel, want in sorted(spec["files"].items()):
        data = urllib.request.urlopen(spec["url"] + rel, timeout=120).read()
        got = sha256(data)
        if got != want:
            raise SystemExit(f"DIGEST_MISMATCH: {spec['name']}/{rel} {got} != {want}")
        p = os.path.join(stage, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "wb").write(data)
    root = os.path.join(cache, "i01")
    os.makedirs(root, exist_ok=True)
    r = subprocess.run([sys.executable, "-I", os.path.join(REPO, "policy/imports/imports.py"),
                        "--json", "--root", root, "import", spec_path, "--source", stage,
                        "--dest", f"third_party/{spec['name']}"], capture_output=True, text=True)
    res = json.loads(r.stdout) if r.stdout.strip().startswith("{") else {"ok": False, "raw": r.stdout + r.stderr}
    if r.returncode != 0 or not res.get("ok"):
        raise SystemExit(f"I01_IMPORT_FAILED: {spec['name']}: {json.dumps(res)[:2000]}")
    return dest


def main(argv):
    if not argv or argv[0].startswith("-"):
        print(__doc__); return 2
    cache, offline = os.path.abspath(argv[0]), "--offline" in argv
    for s in SPECS:
        print(fetch_spec(os.path.join(HERE, "imports", s), cache, offline))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
