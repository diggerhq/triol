# SPDX-License-Identifier: Apache-2.0
"""Retarget the Linux Swift interface for object-only diagnostics."""
import json
from pathlib import Path
import re
import subprocess


def prepare(work, target):
    # Type-check against the open-source toolchain's interface, without an SDK.
    # Drop only unsupported availability and x86 Float80 implementation details.
    paths = json.loads(subprocess.check_output(["swiftc", "-print-target-info"]))["paths"]
    root = Path(paths["runtimeResourcePath"])
    interface = root / "linux/Swift.swiftmodule/x86_64-unknown-linux-gnu.swiftinterface"
    text = interface.read_text().replace("-target x86_64-unknown-linux-gnu", "-target " + target)
    text = re.sub(r"(?m)^@backDeployed\(.*\)\n", "", text)
    for signature, helper in [
        ("formRemainder(dividingBy other: Swift::Float80)", "_stdlib_remainderl"),
        ("formSquareRoot()", "_stdlib_squareRootl"),
    ]:
        declaration = "public mutating func " + signature
        pattern = (r"(?m)^  @[^\n]+" + re.escape(declaration) +
                   r" \{\s+self = " + helper + r"\([^\n]*\)\s+\}")
        text, count = re.subn(pattern, "  " + declaration, text)
        if count != 1:
            raise ValueError(f"unexpected {helper} count {count}")
    module = work / "Swift.swiftmodule"
    module.mkdir()
    (module / "arm64-apple-macos.swiftinterface").write_text(text)
    return root
