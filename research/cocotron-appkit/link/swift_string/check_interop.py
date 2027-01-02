# SPDX-License-Identifier: Apache-2.0
"""Check standalone Clang modules and the shared #862 NSString profile."""
import argparse
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def check(work, paths, modules, shared, missing=False):
    # Header search paths alone may not invalidate an existing Clang PCM.
    with tempfile.TemporaryDirectory(dir=work) as cache:
        flags = ["clang", "-target", "arm64-apple-macosx15.0", "-ffreestanding",
                 "-x", "objective-c", "-fsyntax-only", "-fblocks", "-fobjc-arc",
                 "-fmodules", "-fmodules-cache-path=" + cache, "-I", work]
        if shared:
            flags.extend(["-I", HERE / "shared"])
        for module in modules:
            flags.extend(["-I", paths[module]])
        source = "".join(f"@import {m};\n" for m in modules)
        source += "NSString *make(void) { return [[NSString alloc] initWithBytes:\"\" length:0 encoding:4]; }\n"
        result = subprocess.run([*flags, "-"], input=source, text=True, capture_output=True)
        if missing:
            if result.returncode == 0 or "module 'TirolURLInterop' not found" not in result.stderr:
                raise SystemExit("shared module did not require URL interop\n" + result.stderr)
        elif result.returncode:
            raise SystemExit(result.stderr)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", type=Path, required=True)
    parser.add_argument("--notifications", type=Path, required=True)
    args = parser.parse_args()
    providers = {"TirolStringInterop": HERE, "TirolNotificationInterop": args.notifications,
                 "TirolUTInterop": HERE.parent / "uti", "TirolURLInterop": args.url}
    with tempfile.TemporaryDirectory() as root:
        work = Path(root)
        (work / "objc").mkdir()
        (work / "objc/NSObject.h").write_text("""#pragma once
typedef _Bool BOOL;
__attribute__((objc_root_class))
@interface NSObject
+ (instancetype)alloc;
- (instancetype)init;
- (BOOL)respondsToSelector:(SEL)selector;
- (BOOL)isEqual:(id)object;
@end
""")
        for name in providers:
            check(work, providers, [name], shared=False)
            if name != "TirolURLInterop":
                check(work, providers, [name], shared=True, missing=True)
        check(work, providers, list(providers), shared=True)
        check(work, providers, list(reversed(providers)), shared=True)
        print("PASS four standalone modules, three URL dependency controls and both import orders")
