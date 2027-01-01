# SPDX-License-Identifier: Apache-2.0
import csv
import hashlib
from pathlib import Path
import struct
import subprocess
import sys

scratch = Path(sys.argv[1])
pins = scratch / "research"
compat = pins / "gnustep-objc4-compat"
config = pins / "gnustep-config"
sys.path.insert(0, str(compat / "tools"))
import layer

src, work, out = (scratch / name for name in ("src", "work", "out"))
env, flags = layer.base_cmd(str(config), str(src), str(work), str(out))
cmd = [env.CC, *flags, *layer.layer_flags(str(compat / "include"))]

here = Path(__file__).resolve().parent
cmd += ["-I", pins / "gnustep-objc-encoding"]
units = {
    "F": ("GSFFIInvocation", ["-DNeXTRUNTIME=1"]),
    "K": ("NSKVOSwizzling", ["-DNSKVO_FORCE_PORTABLE", "-include", "common.h",
                             "-include", "objc/encoding.h"]),
    "C": ("NSKeyValueCoding+Caching", ["-DTIROL_UNCACHED_KVC"]),
}


def symbols(option, path):
    return set(subprocess.check_output(["llvm-nm", option, path], text=True).splitlines())


exports = symbols("-gUj", scratch / "runtime/objc/build/libobjc.A.dylib")
with (here / "decisions.tsv").open() as table:
    rows = list(csv.DictReader(table, delimiter="\t"))


def validate(routes):
    for row in routes:
        for name in row["r01"].split(","):
            if name != "-" and "_" + name not in exports:
                raise ValueError(f"{row['interface']}: missing R01 export {name}")


validate(rows)
bad = [dict(r, r01="objc_get_slot2") if r["interface"] == "objc_get_slot2" else r
       for r in rows]
try:
    validate(bad)
except ValueError as error:
    print("REJECT", error)
else:
    sys.exit("missing export control did not fail")

print(env.clang_version())
for tag, (name, extra) in units.items():
    original = src / "libs-base/Source" / (name + ".m")
    print(name, hashlib.sha256(original.read_bytes()).hexdigest())
    if tag == "F":
        # Isolate the next failure once the NeXT selector branch is chosen.
        probe = subprocess.run(cmd + extra + ["-fsyntax-only", original],
                               text=True, capture_output=True)
        if not probe.returncode or "undeclared identifier '__objc_msg_forward2'" not in probe.stderr:
            sys.exit("unexpected GNU hook control: " + probe.stderr)
        print("REJECT NeXTRUNTIME alone: undeclared __objc_msg_forward2")
    path = original
    if tag != "K":
        path = work / original.name
        patch = (here / (name + ".patch")).read_text()
        path.write_text(layer.apply_patch(patch, original.read_text()))
    obj = work / (name + ".o")
    compile_cmd = cmd + extra + ["-c", path, "-o", obj]
    if tag == "C":
        control = subprocess.run(compile_cmd, capture_output=True, text=True)
        if not control.returncode or "'objc/slot.h' file not found" not in control.stderr:
            sys.exit("unexpected slot control: " + control.stderr)
        print("REJECT without shim: 'objc/slot.h' file not found")
        compile_cmd += ["-I", here]
    subprocess.run(compile_cmd, check=True)
    with obj.open("rb") as stream:
        if struct.unpack("<4I", stream.read(16)) != layer.MH:
            sys.exit(f"{name}: expected thin arm64 MH_OBJECT")
    imports = symbols("-uj", obj)
    expected = set()
    for row in rows:
        if tag not in row["tu"] or row["r01"] == "-":
            continue
        targets = {"_" + name for name in row["r01"].split(",")}
        if not targets <= imports:
            sys.exit(f"{name}: {row['interface']} missing imports {targets - imports}")
        expected.update(targets)
    local = {"_" + row["interface"] for row in rows
             if tag in row["tu"] and row["route"] == "encoding"}
    runtime = {s for s in imports if s.startswith(("_objc_", "__objc_", "___objc_",
               "_class_", "_object_", "_ivar_", "_method_", "_sel_"))}
    actual = (imports & exports) | (runtime - local)
    if actual != expected:
        sys.exit(f"{name}: missing {expected - actual}, unexpected {actual - expected}")
    print("PASS thin arm64 MH_OBJECT", name, "R01 imports", *sorted(actual))
