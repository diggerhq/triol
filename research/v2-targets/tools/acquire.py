#!/usr/bin/env python3
"""Fetch pinned corpus archives into a cache outside the repository and
verify their sha256 (original, stdlib only).

Usage: acquire.py [--cache DIR] [--pin] [ID ...]
  --pin   maintainer mode: fill in missing sha256 from the download, which
          must equal GitHub's recorded asset digest when it has one.
Exit 0 when every requested archive is present with its pinned digest,
1 on any mismatch (reason BAD_HASH, printed per archive).
"""
import hashlib
import json
import os
import sys
import subprocess

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
CORPUS = os.path.join(ROOT, "corpus.json")


def default_cache():
    return os.environ.get("TIROL_V2_CACHE") or os.path.join(
        os.environ.get("XDG_CACHE_HOME") or os.path.expanduser("~/.cache"), "tirol-v2-targets")


sys.path.insert(0, HERE)
from macho import Reject  # noqa: E402  one rejection type across the tools


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def archive_path(cache, entry):
    return os.path.join(cache, entry["id"], os.path.basename(entry["url"]))


def check_cache(cache):
    repo = os.path.realpath(os.path.join(ROOT, "..", ".."))
    c = os.path.realpath(cache)
    if c == repo or c.startswith(repo + os.sep):
        raise Reject("CACHE_IN_REPO", f"cache {c} is inside the repository; third-party archives never go in Git")


def verify(entry, path):
    """Raise Reject(BAD_HASH) unless the file at path has the pinned digest."""
    got = sha256_file(path)
    want = entry.get("sha256")
    if not want:
        raise Reject("UNPINNED", f"{entry['id']} has no sha256 in corpus.json")
    if got != want:
        raise Reject("BAD_HASH", f"{entry['id']}: {os.path.basename(path)} sha256 {got} != pinned {want}")
    return got


def fetch(entry, cache, pin=False):
    path = archive_path(cache, entry)
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        tmp = path + ".part"
        subprocess.run(["curl", "-fsSL", "--retry", "4", "--retry-all-errors", "-A", "tirol-e01-acquire",
                        "-o", tmp, entry["url"]], check=True)
        os.replace(tmp, path)
    if pin and not entry.get("sha256"):
        got = sha256_file(path)
        gd = entry.get("github_digest")
        if gd and gd != "sha256:" + got:
            raise Reject("BAD_HASH", f"{entry['id']}: download {got} != GitHub digest {gd}")
        entry["sha256"] = got
    if entry.get("size") and os.path.getsize(path) != entry["size"]:
        raise Reject("BAD_HASH", f"{entry['id']}: size {os.path.getsize(path)} != pinned {entry['size']}")
    verify(entry, path)
    return path


def main(argv):
    args = argv[1:]
    cache, pin = default_cache(), False
    if "--cache" in args:
        i = args.index("--cache")
        cache = args[i + 1]
        del args[i:i + 2]
    if "--pin" in args:
        args.remove("--pin")
        pin = True
    check_cache(cache)
    corpus = json.load(open(CORPUS))
    bad = 0
    for e in corpus["apps"]:
        if args and e["id"] not in args:
            continue
        try:
            fetch(e, cache, pin)
            print(f"OK   {e['id']} {e['sha256']}")
        except Reject as r:
            print(f"FAIL {r}")
            bad += 1
    if pin:
        with open(CORPUS, "w") as f:
            json.dump(corpus, f, indent=1)
            f.write("\n")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
