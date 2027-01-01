#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Import the pinned UCD subset through I01 (policy/imports/imports.py).

I01 fetches `tarball` specs with GNU tar, which cannot open UCD.zip. This
shim does the fetch step only: download, verify sha256 == spec.revision,
stage spec.subset and the pinned licence texts, then hand the staged tree
to `imports.py import --source` so scanning, licensing and the A11 sidecar
are I01's. Standard-library Python 3.10+.

  fetch.py [--zip PATH] [--dest REL]   default dest: <this dir>/../third_party/ucd
"""
import argparse, hashlib, io, json, os, subprocess, sys, tempfile, urllib.request, zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "../../../.."))
SPEC = os.path.join(HERE, "ucd-15.1.0.json")


def get(url):
    return urllib.request.urlopen(url, timeout=120).read()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--zip", help="local copy of UCD.zip (still verified)")
    ap.add_argument("--dest", default=os.path.relpath(os.path.join(HERE, "../third_party/ucd"), REPO))
    a = ap.parse_args()
    spec = json.load(open(SPEC, encoding="utf-8"))
    data = open(a.zip, "rb").read() if a.zip else get(spec["url"])
    # A11 wants "sha256:<hex>"; I01's own tarball path wants bare hex (see README, Stubs).
    got = "sha256:" + hashlib.sha256(data).hexdigest()
    if got != spec["revision"]:
        sys.exit(f"DIGEST_MISMATCH: {spec['url']} sha256 {got} != {spec['revision']}")
    with tempfile.TemporaryDirectory(prefix="ucd-") as tmp:
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            for name in spec["subset"]:
                out = os.path.join(tmp, name)
                os.makedirs(os.path.dirname(out), exist_ok=True)
                with open(out, "wb") as f:
                    f.write(z.read(name))
        os.makedirs(os.path.join(tmp, "LICENSES"))
        for lid, src in spec["license_texts"].items():
            text = get(src["url"])
            if hashlib.sha256(text).hexdigest() != src["sha256"]:
                sys.exit(f"DIGEST_MISMATCH: licence text {lid} from {src['url']}")
            with open(os.path.join(tmp, "LICENSES", lid + ".txt"), "wb") as f:
                f.write(text)
        r = subprocess.run([sys.executable, "-I", os.path.join(REPO, "policy/imports/imports.py"),
                            "--root", REPO, "import", SPEC, "--source", tmp, "--dest", a.dest])
    return r.returncode


if __name__ == "__main__":
    sys.exit(main())
