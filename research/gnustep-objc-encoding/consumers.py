# SPDX-License-Identifier: Apache-2.0
from pathlib import Path
import struct
import subprocess
import sys

scratch = Path(sys.argv[1])
pins = scratch / "pins/research"
compat = pins / "gnustep-objc4-compat"
config = pins / "gnustep-config"
sys.path.insert(0, str(compat / "tools"))
import layer

src, work, out = (scratch / name for name in ("src", "work", "out"))
env, flags = layer.base_cmd(str(config), str(src), str(work), str(out))
cmd = [env.CC, *flags, *layer.layer_flags(str(compat / "include"))]
files = [src / row.split("\t")[1]
         for row in (config / "results/build-files.tsv").read_text().splitlines()
         if "'objc/encoding.h' file not found" in row]
assert len(set(files)) == len(files) == 12


def compile_one(path, include, extra=()):
    obj = work / (path.stem + ".o")
    r = subprocess.run(cmd + ["-I", include, *extra, "-ferror-limit=0", "-c", path, "-o", obj],
                       capture_output=True, text=True)
    if r.returncode:
        return [line.replace(str(src) + "/", "") for line in r.stderr.splitlines()
                if "error:" in line] or [r.stderr]
    with obj.open("rb") as f:
        assert struct.unpack("<4I", f.read(16)) == layer.MH
    return []


probe = compile_one(Path("method.m"), Path.cwd())
assert not probe, probe
drop = work / "drop"
(drop / "objc").mkdir(parents=True, exist_ok=True)
header = Path("objc/encoding.h").read_text()
decl = "int objc_sizeof_type(const char *);"
assert header.count(decl) == 1
(drop / "objc/encoding.h").write_text(header.replace(decl, ""))
errors = compile_one(files[0], drop)
missing = [e for e in errors if "undeclared function 'objc_sizeof_type'" in e]
assert missing, errors
print("REJECT", missing[0])
control = src / "libs-base/Source/NSConnection.m"
errors = compile_one(control, drop)
assert errors and "undeclared function 'objc_sizeof_type'" in errors[0], errors[:1]
print("REJECT", errors[0])
passed = 0
for path in files:
    errors = compile_one(path, Path.cwd())
    (work / (path.name + ".errors")).write_text("\n".join(errors))
    assert not any("undeclared function 'objc_sizeof_type'" in e for e in errors)
    if errors:
        print("FAIL", errors[0])
    else:
        print("PASS", path.name, "thin arm64 MH_OBJECT")
        passed += 1
print(f"{passed}/{len(files)} compiled")
# The portable KVO branch omits the encoding include that the default
# branch uses. Check it separately so it cannot mask a baseline failure.
portable = compile_one(src / "libs-base/Source/NSKVOSwizzling.m", Path.cwd(),
                       ["-DNSKVO_FORCE_PORTABLE", "-include", "common.h",
                        "-include", "objc/encoding.h"])
assert not portable, portable
print("PASS NSKVOSwizzling.m thin arm64 MH_OBJECT (portable variant only)")
sys.exit(passed != len(files))
