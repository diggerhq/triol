# SPDX-License-Identifier: Apache-2.0
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.cf_overlay.signed import check

# research/darling-userland/submodules.lock, src/external/swift-system
REV = "c8a44d836fe7913603e246acab7c528c2e780168"


def path_sources(out):
    repo = Path(sys.argv[10]).resolve()
    sources = []
    for unit in [
        "FilePath/" + x
        for x in [
            "FilePath",
            "FilePathComponents",
            "FilePathComponentView",
            "FilePathParsing",
            "FilePathString",
            "FilePathSyntax",
            "FilePathWindows",
        ]
    ] + [
        "SystemString",
        "PlatformString",
        "Util",
        "UtilConsumers",
        "Internals/CInterop",
        "Internals/Mocking",
        "Internals/Backcompat",
        "Internals/Exports",
    ]:
        text = subprocess.check_output(
            ["git", "-C", repo, "show", f"{REV}:Sources/System/{unit}.swift"],
            encoding="utf-8",
        )
        # Keep the upstream notices and only the path utilities. The rest
        # of these two units depends on errno, raw buffers and thread storage.
        if unit == "Util":
            text = (
                text[: text.index("*/") + 2]
                + "\n"
                + text[
                    text.index("// Run a precondition") : text.index(
                        "/// Calls `body` with a temporary buffer"
                    )
                ]
            )
        if unit == "Internals/Exports":
            text = (
                text[: text.index("*/") + 2]
                + "\nimport Darwin\n"
                + text[
                    text.index("// strlen for the platform string") : text.index(
                        "// TLS"
                    )
                ]
            )
        p = out / (Path(unit).name + ".swift")
        p.write_text(text)
        sources.append(p)
    return ["-D", "SYSTEM_PACKAGE_DARWIN", *sources]


if len(sys.argv) != 11:
    raise SystemExit(
        "expected CACHE RUNTIME SRC SDK LAYOUT TSTART KERNEL OUT THIN SWIFT_SYSTEM_REPO"
    )
check(
    sys.argv[1:10],
    module="System",
    source=HERE / "system",
    ordinal=39,
    count=3,
    main="/bin/paths",
    main_source="main.c",
    sources=path_sources,
)
