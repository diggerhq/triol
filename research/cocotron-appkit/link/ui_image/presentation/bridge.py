# SPDX-License-Identifier: Apache-2.0
"""Compile the arm64 Darwin ObjectiveC Boolean overlay and check its thunks."""

import os
import re
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent


def build(cache, runtime, headers, out):
    res = runtime / "res"
    fw = headers / "System/Library/Frameworks"
    flags = [
        cache / "tc/usr/bin/swiftc",
        "-frontend",
        "-swift-version",
        "6",
        "-target",
        "arm64-apple-macosx27.0",
        "-sdk",
        headers,
        "-resource-dir",
        res,
        "-disable-readonly-static-objects",
        "-module-cache-path",
        out / "bool-cache",
        "-disable-implicit-string-processing-module-import",
        "-parse-as-library",
        "-enable-library-evolution",
        "-O",
        "-Xcc",
        f"-F{fw}",
        "-Xcc",
        f"-F{fw}/CoreServices.framework/Frameworks",
        "-Xcc",
        "-fno-implicit-module-maps",
        "-Xcc",
        "-DTARGET_OS_WASI=0",
        "-Xcc",
        f"-fmodule-map-file={res}/shims/module.modulemap",
    ]
    env = dict(os.environ, LD_LIBRARY_PATH=str(cache / "hostlibs"))
    subprocess.run(
        [
            *flags,
            "-emit-module",
            "-module-name",
            "ObjectiveC",
            HERE / "bool/ObjectiveC.swift",
            "-o",
            out / "ObjectiveC.swiftmodule",
        ],
        check=True,
        env=env,
    )
    minimal = [
        *flags,
        "-Xcc",
        f"-fmodule-map-file={HERE.parent.parent}/ui_draw/module.modulemap",
        "-module-name",
        "Minimal",
        HERE / "bool/Minimal.swift",
    ]
    # The pinned compiler aborts on this input. Keep reproduction opt-in.
    if os.environ.get("REPRO_MISSING_OBJC_BOOL") == "1":
        omitted = subprocess.run(
            [*minimal, "-emit-ir", "-o", out / "omitted.ll"],
            env=env,
            cwd=out,
            capture_output=True,
            text=True,
            check=False,
        )
        (out / "omitted.log").write_text(omitted.stderr)
        if (
            omitted.returncode == 0
            or "could not find Objective-C bridge type for type 'Bool'"
            not in omitted.stderr
        ):
            raise ValueError("unexpected ObjectiveC omission outcome")
    for mode, file, pattern in [
        (
            "-emit-silgen",
            "Minimal.sil",
            r"isFlippedSbvgTo : .*objc_method.* -> ObjCBool",
        ),
        ("-emit-ir", "Minimal.ll", r"define internal zeroext i1 .*isFlippedSbvgTo"),
    ]:
        subprocess.run(
            [*minimal, "-I", out, mode, "-o", out / file], check=True, env=env
        )
        if not re.search(pattern, (out / file).read_text()):
            raise ValueError(pattern)
