#!/usr/bin/env python3
"""Negative control: copy R01's runtime source, plant a method-cache bug, build it.

  plant.py --r01 R01_RUNTIME_OBJC_DIR --out DIR [build.py options...]

The bug: cache_t::eraseNolock returns at once, so no cache is ever flushed.
Every method_setImplementation / method_exchangeImplementations /
class_replaceMethod / class_addMethod after a send leaves the old IMP cached.
The suite's cache_* tests must fail against the result; the build uses R01's
own tools/build.py, so only the planted line differs. Writes DIR/libobjc.A.dylib.
"""
import argparse, os, shutil, subprocess, sys

ANCHOR = "void cache_t::eraseNolock(const char *func)\n{\n"
PLANT = ANCHOR + "    return;  // R05 PLANTED BUG (negative control): never flush\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--r01", required=True, help="R01's runtime/objc directory")
    ap.add_argument("--out", required=True)
    a, rest = ap.parse_known_args()
    src = os.path.abspath(a.r01)
    out = os.path.abspath(a.out)
    tree = os.path.join(out, "src")
    if os.path.exists(tree):
        shutil.rmtree(tree)
    shutil.copytree(src, tree, ignore=shutil.ignore_patterns("build"))
    path = os.path.join(tree, "upstream", "runtime", "objc-cache.mm")
    with open(path) as fh:
        text = fh.read()
    if text.count(ANCHOR) != 1:
        sys.exit("plant.py: anchor not found exactly once in objc-cache.mm")
    with open(path, "w") as fh:
        fh.write(text.replace(ANCHOR, PLANT))
    print("planted in %s" % path)
    subprocess.run([sys.executable, "-I", os.path.join(tree, "tools", "build.py"),
                    "--out", os.path.join(out, "build")] + rest, check=True)
    shutil.copy(os.path.join(out, "build", "libobjc.A.dylib"), os.path.join(out, "libobjc.A.dylib"))
    print("wrote %s" % os.path.join(out, "libobjc.A.dylib"))


if __name__ == "__main__":
    main()
