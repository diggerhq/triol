"""Shared helpers for spec/dynamic (C02). Standard library only."""
import hashlib
import json
import os
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(SPEC))
TARGET = "jq-1.8.2-macos-arm64"
INVENTORY = "research/targets/inventory/%s.json" % TARGET
FAMILIES = "research/targets/inventory/%s.families.json" % TARGET
MANIFEST = "research/targets/manifests/%s.json" % TARGET
TASKS = "planning/tasks.json"
PROVIDERS = "spec/dynamic/providers.json"
REAL = "spec/dynamic/evidence/real-jq.json"
GEN = os.path.join(ROOT, "runtime/plan/fixtures")

# Header flag and section types that mark thread-local variables.
MH_HAS_TLV_DESCRIPTORS = 0x800000
S_REGULAR, S_ZEROFILL = 0x0, 0x1
S_THREAD_LOCAL_FIRST, S_THREAD_LOCAL_ZEROFILL, S_THREAD_LOCAL_LAST = 0x11, 0x12, 0x15
LC_SEGMENT_64 = 0x19


def path(rel):
    return os.path.join(ROOT, rel)


def load(rel):
    with open(path(rel)) as fh:
        return json.load(fh)


def sha256_file(p):
    with open(p, "rb") as fh:
        return hashlib.sha256(fh.read()).hexdigest()


def dump(obj):
    return json.dumps(obj, indent=1, sort_keys=True) + "\n"


def gen():
    """A12's original fixture writer, imported (not copied) for synthetic images."""
    if GEN not in sys.path:
        sys.path.insert(0, GEN)
    import gen as g  # noqa: E402
    return g


def tplan_bin():
    """Build A12's tplan outside Git and return its path."""
    tdir = os.environ.get("C02_TARGET_DIR") or os.path.join(os.environ.get("TMPDIR", "/tmp"), "tirol-c02-target")
    subprocess.run(["cargo", "build", "--locked", "--release", "-q"], cwd=path("runtime/plan"), check=True,
                   env=dict(os.environ, CARGO_TARGET_DIR=tdir))
    return os.path.join(tdir, "release", "tplan")


def tplan(binary, args):
    r = subprocess.run([binary] + args, capture_output=True, text=True)
    out = r.stdout.strip()
    try:
        doc = json.loads(out) if out else None
    except ValueError:
        doc = {"raw": out}
    return r.returncode, doc


def strip_tlv(data):
    """Diagnostic only: clear TLV markers so the planner can show the next divergence.
    The result is never committed and never counts as the target."""
    b = bytearray(data)
    flags = struct.unpack_from("<I", b, 24)[0]
    struct.pack_into("<I", b, 24, flags & ~MH_HAS_TLV_DESCRIPTORS)
    ncmds = struct.unpack_from("<I", b, 16)[0]
    p = 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", b, p)
        if cmd == LC_SEGMENT_64:
            nsects = struct.unpack_from("<I", b, p + 64)[0]
            for i in range(nsects):
                s = p + 72 + 80 * i
                fl = struct.unpack_from("<I", b, s + 64)[0]
                t = fl & 0xFF
                if S_THREAD_LOCAL_FIRST <= t <= S_THREAD_LOCAL_LAST:
                    new = S_ZEROFILL if t == S_THREAD_LOCAL_ZEROFILL else S_REGULAR
                    struct.pack_into("<I", b, s + 64, (fl & ~0xFF) | new)
        p += size
    return bytes(b)


def flat_provider(install, names, chained=True):
    """Synthetic flat provider dylib exporting `names` (all at __TEXT+0x1000)."""
    g = gen()
    return g.image(kind="lib", install=install, exports={n: (0, 0x1000) for n in names}, chained=chained)
