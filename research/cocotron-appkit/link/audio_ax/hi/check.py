# SPDX-License-Identifier: Apache-2.0
"""Replay one expanded HIServices ld64.lld command in a fresh directory."""

import hashlib
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[4] / "integration/ghostty"))
import probe

baseline, marker, fixture, audio, system, out = (
    Path(p).resolve() for p in sys.argv[1:7]
)
args = sys.argv[7:]
others = []
if "--others" in args:
    stop = args.index("--others")
    others = args[stop + 1 :]
    args = args[:stop]
out.mkdir()
hi = out / "HIServices"
provider = fixture / "provider.o"
client = fixture / "client.o"
HI = "/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/HIServices.framework/Versions/A/HIServices"
MARK = "/usr/lib/libTirolAXMarkers.dylib"
CORE = "/System/Library/Frameworks/CoreAudio.framework/Versions/A/CoreAudio"
SYS = "/usr/lib/libSystem.B.dylib"
old = set((here / "retained.txt").read_text().splitlines())
markers = set((here / "markers.txt").read_text().splitlines())
combined = set((here.parent / "exports.txt").read_text().splitlines())
ax = {n for n in combined if n.startswith("__AX")}
sound = combined - ax


def require(ok, detail):
    if not ok:
        raise SystemExit(str(detail))


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def lines(*cmd):
    return sp.check_output(cmd, text=True).splitlines()


def verify(path, identity, expected):
    require(lines("llvm-lipo", "-archs", path)[0].strip() == "arm64", path)
    require(
        lines("llvm-objdump", "--macho", "--dylib-id", path)[1:] == [identity], identity
    )
    trie = lines("llvm-objdump", "--macho", "--exports-trie", path)
    entries = [row.split()[1] for row in trie if row.startswith("0x")]
    require(sorted(entries) == sorted(expected), (path, entries))
    require(sorted(lines("llvm-nm", "-gjU", path)) == sorted(expected), path)


def check_bindings(path, expected):
    data = path.read_bytes()
    loads = [d["name"] for d in probe.macho.read(data)["dylibs"]]
    require("/usr/lib/libc05fix.dylib" not in loads, loads)
    actual = {}
    for name, ordinal, weak in probe.chained(data):
        if name in expected:
            require(not weak and 0 < ordinal <= len(loads), name)
            require(name not in actual, name)
            actual[name] = loads[ordinal - 1]
    require(actual == expected, (actual, expected))
    return loads


def check_other(path):
    ids = lines("llvm-objdump", "--macho", "--dylib-id", path)[1:]
    require(not set(ids) & {HI, CORE, MARK, "/usr/lib/libc05fix.dylib"}, (path, ids))
    defined = set(lines("llvm-nm", "-jU", path))
    conflict = defined & (markers | combined)
    require(not conflict, (path, conflict))
    loads = [d["name"] for d in probe.macho.read(Path(path).read_bytes())["dylibs"]]
    require("/usr/lib/libc05fix.dylib" not in loads, path)


def link(name, flags, error=None, missing=None):
    result = sp.run(
        [
            "ld64.lld",
            *flags,
            "-undefined",
            "error",
            "--error-limit=0",
            "-o",
            out / name,
        ],
        text=True,
        capture_output=True,
        check=False,
    )
    (out / (name + ".log")).write_text(result.stderr)
    errors = [
        line.split("error: ", 1)[1]
        for line in result.stderr.splitlines()
        if "error: " in line
    ]
    if error:
        require(
            result.returncode
            and sorted(errors) == sorted(error + ": " + n for n in missing),
            result.stderr,
        )
    else:
        require(not result.returncode, result.stderr)


require(
    (len(old), len(markers), len(ax), len(sound)) == (24, 8, 4, 6),
    "unexpected export inventory",
)
require(
    sha(provider) == "850ed600ad686658fb32714b51c7e489e1bfc61b592ceaab523f7aa4d57e9725",
    "use #786 check.py provider.o",
)
verify(baseline, HI, old)
verify(marker, MARK, markers)
verify(audio, CORE, sound)
require(
    args.count("-exported_symbols_list") == 1
    and "-syslibroot" in args
    and "-dead_strip" in args
    and "-o" not in args,
    "expected original flags without -o",
)
(index,) = (i for i, arg in enumerate(args) if Path(arg).name == "AXTextMarker.c.o")
require(
    set(lines("llvm-nm", "-gjU", args[index])) == markers | ax,
    "expected full marker object",
)
for path in [system, *others]:
    check_other(path)
link("control", args)
require(
    sha(out / "control") == sha(baseline), "original link did not reproduce baseline"
)
exports = out / "expanded.api"
exports.write_text("\n".join(sorted(old | ax)) + "\n")
args[args.index("-exported_symbols_list") + 1] = str(exports)
link("duplicate", [*args, provider], "duplicate symbol", ax)
# AXCodec must share the CF type registrations of the public marker image.
args[index] = str(marker)
link(hi.name, [*args, provider])
verify(hi, HI, old | ax)
require(
    not set(lines("llvm-nm", "-jU", hi)) & (markers | sound), "private duplicate in HI"
)
loads = check_bindings(hi, dict.fromkeys(markers, MARK))
require(sorted(loads) == sorted([MARK, *check_bindings(baseline, {})]), loads)
flags = [
    "-syslibroot",
    args[args.index("-syslibroot") + 1],
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "14",
    "27",
    "-Z",
    "-fixup_chains",
    "-no_uuid",
    "-adhoc_codesign",
    "-pagezero_size",
    "0x4000",
    client,
    system,
    audio,
]
link("omitted", [*flags, baseline], "undefined symbol", ax)
link("client", [*flags, hi])
expected = {**dict.fromkeys(sound, CORE), **dict.fromkeys(ax, HI), "_write": SYS}
require(
    sorted(check_bindings(out / "client", expected)) == sorted([CORE, HI, SYS]),
    "client dependencies",
)
print(
    "PASS", sha(baseline), "->", sha(hi), "24+4 exports, 8 shared markers, 6 CoreAudio"
)
