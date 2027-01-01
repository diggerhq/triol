#!/usr/bin/env python3
"""Sealed holdout commitment (original).

sealed_id = sha256(b"tirol-holdout-v0\\0" + opening_bytes), where opening_bytes is
the canonical JSON (sorted keys, no spaces) of the holdout identity plus a
256-bit random nonce. Only sealed_id is committed. The evaluator holds the
opening privately and can prove later, with `verify`, which project was sealed.

Usage: holdout.py verify OPENING_FILE [SEALED_JSON]
"""
import hashlib
import json
import os
import sys

DOMAIN = b"tirol-holdout-v0\0"
REQUIRED = {"v", "project", "tag", "asset_url", "asset_sha256", "binary_sha256", "nonce"}


def seal(opening_bytes):
    o = json.loads(opening_bytes)
    if json.dumps(o, sort_keys=True, separators=(",", ":")).encode() != opening_bytes:
        raise ValueError("opening is not canonical JSON")
    missing = REQUIRED - set(o)
    if missing:
        raise ValueError(f"opening lacks {sorted(missing)}")
    if len(bytes.fromhex(o["nonce"])) < 32:
        raise ValueError("nonce shorter than 256 bits")
    return hashlib.sha256(DOMAIN + opening_bytes).hexdigest()


def main(argv):
    if len(argv) < 3 or argv[1] != "verify":
        print(__doc__, file=sys.stderr)
        return 64
    sealed_path = argv[3] if len(argv) > 3 else os.path.join(os.path.dirname(__file__), "..", "holdout", "sealed.json")
    want = json.load(open(sealed_path))["sealed_id"]
    try:
        got = seal(open(argv[2], "rb").read())
    except ValueError as e:
        print(f"FAIL {e}")
        return 1
    if got != want:
        print(f"FAIL sealed id mismatch: opening gives {got}, committed {want}")
        return 1
    print(f"PASS opening matches sealed id {want}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
