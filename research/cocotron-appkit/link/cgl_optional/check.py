# SPDX-License-Identifier: Apache-2.0
"""Exercise the pinned renderer and PAL wrappers in a single-thread host fixture."""

import hashlib
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
root, out = (Path(arg).resolve() for arg in sys.argv[1:])
sp.run([sys.executable, "-IB", here / "prepare.py", root, out], check=True)
wtf = (root / "Source/WTF/wtf/cocoa/SoftLinking.h").read_bytes()
if (
    hashlib.sha256(wtf).hexdigest()
    != "bd9b31f7b7d36ea9b6ffc8dfa4e2114b948519e7d7dd8f42acadaad4c8582be2"
):
    sys.exit("unexpected soft-link macros")
lines = wtf.decode().splitlines(keepends=True)
# Framework, header and required-function definitions at the pinned WTF revision.
macros = "".join(lines[412:430] + lines[592:606] + lines[610:631])
pal = root / "Source/WebCore/PAL/pal/cocoa"
for suffix in ("mm", "h"):
    for line in (pal / ("OpenGLSoftLinkCocoa." + suffix)).read_text().splitlines():
        if line.startswith("SOFT_LINK_FRAMEWORK_FOR_SOURCE") or (
            "CGL" in line and "Renderer" in line
        ):
            macros += line + "\n"
(out / "pal.inc").write_text(
    "#ifdef __APPLE__\n"
    + lines[39]
    + "#else\n#define _STORE_IN_DLSYM_SECTION\n#endif\n"
    + macros
)
source = root / "Source/WebCore/platform/mac/PlatformScreenMac.mm"
for name, flags in [("stock", []), ("guard", ["-ivfsoverlay", out / "overlay.json"])]:
    # Exercise Clang's actual VFS lookup without requiring the SDK headers.
    raw = sp.check_output(
        ["clang", "-E", "-P", "-x", "c", "-std=c23", *flags, "-"],
        input=f'#embed "{source}"\n',
        text=True,
    )
    text = bytes(int(part) for part in raw.split(",")).decode()
    if text != (source if not flags else out / source.name).read_text():
        sys.exit("unexpected overlay contents")
    start = text.index("PlatformGPUID gpuIDForDisplayMask(GLuint displayMask)\n{")
    (out / "renderer.inc").write_text(text[start : text.index("\n}", start) + 2] + "\n")
    obj = out / (name + ".o")
    exe = out / name
    args = [
        "clang++",
        "-O2",
        "-std=c++20",
        "-fblocks",
        "-I",
        out,
        "-c",
        here / "fixture.cpp",
    ]
    sp.run(
        [*args, "--target=arm64-apple-macos14", "-o", out / (name + ".arm64.o")],
        check=True,
    )
    sp.run([*args, "-o", obj], check=True)
    sp.run(["cc", obj, "-o", exe], check=True)
    for case in "aqdxes123f":
        status = sp.run([exe, case], check=False).returncode
        expected = 80 if name == "stock" and case in "aqdx" else 0
        if status != expected:
            sys.exit(f"{name} case {case}: {status}, expected {expected}")
    print(name, "PASS")
