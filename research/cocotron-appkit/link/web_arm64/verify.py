# SPDX-License-Identifier: Apache-2.0
"""Check the linked framework and independently repeat its link without the two dependencies."""

import re
import shlex
import subprocess as sp
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from transform import draw, require


def output(*args):
    return sp.check_output(args, text=True)


def main(build):
    name = "JavaScriptCore.framework/Versions/A/JavaScriptCore"
    image = build / "lib" / name
    header = (
        output("llvm-objdump", "--macho", "--private-header", image)
        .splitlines()[-1]
        .split()
    )
    require(
        "architecture and flags",
        {"ARM64", "DYLIB", "NOUNDEFS", "TWOLEVEL"}.issubset(header),
        True,
    )
    require(
        "install name",
        output("llvm-objdump", "--macho", "--dylib-id", image).splitlines()[-1],
        "/System/Library/Frameworks/" + name,
    )
    exports = set(output("llvm-nm", "-gjU", image).splitlines())
    require(
        "JS API",
        {"_JSEvaluateScript", "_JSGlobalContextCreate", "_JSGlobalContextRelease"}
        <= exports,
        True,
    )
    require("private wrappers", exports & {"_setiopolicy_np", "_getiopolicy_np"}, set())
    imports = output("llvm-nm", "-um", image)
    metadata = {
        "_MDItemSetAttribute",
        "_MDItemCreate",
        "_kMDItemDownloadedDate",
        "_kMDItemWhereFroms",
    }
    for provider, names in [
        ("Metadata", metadata),
        ("libSystem", {"___iopolicysys", "__pthread_clear_qos_tsd"}),
    ]:
        for symbol in names:
            require(symbol, f" {symbol} (from {provider})" in imports, True)
    commands = output("ninja", "-C", build, "-t", "commands", "JavaScriptCore")
    link = shlex.split(commands.splitlines()[-1])
    require("link driver", link[:2] + link[-2:], [":", "&&", "&&", ":"])
    args = link[2:-2]
    index = args.index("-o") + 1
    require("framework", args[index], "lib/" + name)
    args[index] = "omitted"
    args.remove(str(build / "policy.o"))
    args.remove(
        str(build)
        + "/../libs/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/Metadata.framework/Versions/A/Metadata"
    )
    result = sp.run(args, cwd=build, capture_output=True, text=True, check=False)
    require(
        "omission",
        (
            result.returncode != 0,
            set(re.findall(r"undefined symbol: (\S+)", result.stderr)),
        ),
        (True, metadata | {"_setiopolicy_np"}),
    )
    print(
        "PASS JavaScriptCore strict link, imports, exports and omission",
        draw.digest(image),
    )


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
