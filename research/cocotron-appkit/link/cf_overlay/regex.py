# SPDX-License-Identifier: Apache-2.0
"""Build Swift's parser, Unicode support and regex engine from the release tag."""

import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.cf_overlay.signed import check

REV = "7581e7b803d2ccc58409e45e1bfde40146cb8e41"


def build(out, run, swift, clang):
    repo = Path(sys.argv[10]).resolve()
    archive = subprocess.check_output(
        [
            "git",
            "-C",
            repo,
            "archive",
            REV,
            "Sources/_RegexParser",
            "Sources/_StringProcessing",
            "Sources/_CUnicode",
        ]
    )
    subprocess.run(["tar", "-xC", out], input=archive, check=True)
    src = Path("Sources")
    objects = []
    for c in sorted((out / src / "_CUnicode").glob("*.c")):
        obj = c.stem + ".o"
        run(*clang, "-Dswift_StringProcessing_EXPORTS", "-c", c, "-o", obj)
        objects.append(obj)
    macros = Path(sys.argv[1]).resolve() / "build-core/availability-macros.def"
    flags = [f for f in swift if f != "-enable-library-evolution"]
    flags[flags.index("-swift-version") + 1] = "5"
    flags += [
        "-enable-experimental-feature",
        "AllowRuntimeSymbolDeclarations",
        "-I",
        out,
    ]
    for line in macros.read_text().splitlines():
        if line.startswith(
            ("SwiftStdlib 5.7:", "SwiftStdlib 5.9:", "SwiftStdlib 6.0:")
        ):
            flags.extend(["-define-availability", line])
    for module in ["_RegexParser", "_StringProcessing"]:
        if module == "_StringProcessing":
            flags += ["-enable-library-evolution", "-DRESILIENT_LIBRARIES"]
        obj = module + ".o"
        run(
            *flags,
            "-module-name",
            module,
            "-emit-object",
            *sorted(p.relative_to(out) for p in (out / src / module).rglob("*.swift")),
            "-emit-module-path",
            module + ".swiftmodule",
            "-o",
            obj,
        )
        objects.insert(0, obj)
    return objects


boundary = sys.argv[11:] == ["--word-boundary"]
if len(sys.argv) != 11 and not boundary:
    raise SystemExit(
        "expected CACHE RUNTIME SRC SDK LAYOUT TSTART KERNEL OUT THIN REGEX_REPO [--word-boundary]"
    )
check(
    sys.argv[1:10],
    module="_StringProcessing",
    source=HERE / "regex",
    ordinal=43,
    count=4,
    main="/bin/regex",
    main_source="main.c",
    build=build,
    client_flags=["-enable-bare-slash-regex"]
    + (["-DWORD_BOUNDARY"] if boundary else []),
)

# The pinned executable loads a 17-byte literal at 0x100142828 and calls
# the versioned initializer at 0x100142850. Require those bytes in the client.
with Path(sys.argv[9]).open("rb") as image:
    image.seek(0x913F30)
    pattern = image.read(17)
if (
    pattern != rb"/[^\w@%+=:,.\/-]/"
    or pattern not in (Path(sys.argv[8]) / "client").read_bytes()
):
    raise ValueError("unexpected regex literal")
