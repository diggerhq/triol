# SPDX-License-Identifier: Apache-2.0
"""Exercise the pinned AV1 entry points and loader macros in cold processes."""

import hashlib
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
wk, out = (Path(a).resolve() for a in sys.argv[1:])
root = wk / "Source"
sp.run([sys.executable, "-IB", here / "prepare.py", wk, out], check=True)


def pinned(file, sha, spans):
    data = (root / file).read_bytes()
    if hashlib.sha256(data).hexdigest() != sha:
        sys.exit("unexpected " + file)
    lines = data.decode().splitlines(keepends=True)
    return "\n".join("".join(lines[a - 1 : b]) for a, b in spans)


(out / "macros.inc").write_text(
    pinned(
        "WTF/wtf/cocoa/SoftLinking.h",
        "bd9b31f7b7d36ea9b6ffc8dfa4e2114b948519e7d7dd8f42acadaad4c8582be2",
        [(404, 436), (556, 591), (633, 681)],
    )
)
vt = "WebCore/platform/cocoa/VideoToolboxSoftLink."
(out / "source.inc").write_text(
    pinned(
        vt + "cpp",
        "20341290ff05e6a488b7f39d8b214ad13bff3efe3d3ed721aca8390af05815d3",
        [(36, 36), (54, 54), (58, 58), (90, 97)],
    )
)
(out / "header.inc").write_text(
    pinned(
        vt + "h",
        "cb4468f9ff7d7c7a5fabaca84f4e769ec73a7b6346375f6592cb38a72b974f1b",
        [(37, 37), (67, 68), (75, 76), (136, 151)],
    )
)
source = root / "WebCore/platform/graphics/cocoa/AV1UtilitiesCocoa.mm"
compile_args = [
    "clang++",
    "-O2",
    "-std=c++20",
    "-fblocks",
    "-I",
    out,
    "-c",
    here / "fixture.cpp",
]
sp.run([*compile_args, "-DLOADER", "-o", out / "loader.o"], check=True)
for variant, flags in [
    ("stock", []),
    ("guard", ["-ivfsoverlay", out / "overlay.json"]),
]:
    raw = sp.check_output(
        ["clang", "-E", "-P", "-x", "c", "-std=c23", *flags, "-"],
        input=f'#embed "{source}"\n',
        text=True,
    )
    text = bytes(int(n) for n in raw.split(",")).decode()
    if text != (out / source.name if flags else source).read_text():
        sys.exit("overlay mismatch")
    (out / "av1.inc").write_text(
        text[
            text.index(
                "static bool videoToolboxAvailableForAV1()"
                if flags
                else "std::optional<MediaCapabilitiesInfo> validateAV1Parameters"
            ) : text.rindex("\n}\n\n#endif")
        ]
    )
    exe = out / variant
    obj = exe.with_suffix(".o")
    sp.run([*compile_args, *(["-DGUARDED"] if flags else []), "-o", obj], check=True)
    sp.run(["c++", obj, out / "loader.o", "-o", exe], check=True)
    for path, cases in [("h", "awmyn"), ("v", "awmynuil23456789")]:
        for case in cases:
            status = sp.run([exe, path + case], check=False).returncode
            expected = 80 if case == "a" and not flags else 0
            if status != expected:
                sys.exit(f"{variant} {path}{case}: got {status}, expected {expected}")
        print(variant, path, "PASS", len(cases))
        if flags:
            for suffix, expected in [("ar", 82), ("ap", 0)]:
                status = sp.run([exe, path + suffix], check=False).returncode
                if status != expected:
                    sys.exit(f"{path}{suffix}: got {status}, expected {expected}")
            print(path, "later required load PASS")
