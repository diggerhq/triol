# SPDX-License-Identifier: Apache-2.0
"""Compile only libpthread, preserving the full I03 clean SDK and Xcode recipe."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

root = Path.cwd()
sys.path.insert(0, str(root / "research/apple-oss-userland"))
import sweep

out = root / "out"
(out / "logs").mkdir(parents=True)
libs = json.loads((Path(sweep.HERE) / "sweep.json").read_text())["libraries"]
name = "libpthread"
os.environ["SOURCE_DATE_EPOCH"] = sweep.SOURCE_DATE_EPOCH

for lib in libs:
    src = sweep.fetch(lib, str(out))
    allowed, bad = sweep.scan(lib, src, str(out))
    for rel in sorted(allowed):
        dest = out / "clean" / lib["name"] / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(Path(src) / rel, dest)
    if lib["name"] == name:
        excluded = bad
        units = sweep.units(lib, src)
        digest = lib["sha256"]

sweep.make_sdk(libs, str(out))
clean = str(out / "clean" / name)
denied = {}
for path in ("src/types_internal.h", "kern/kern_internal.h"):
    denied[path] = excluded[path]
    assert denied[path] == "APPLE_NON_OPEN_TERMS" and not (Path(clean) / path).exists()
assert len(units) == 13 and len(set(units)) == 13
dirs = sweep.include_dirs(clean)
flags = sweep.options[name][0]
original = flags.copy()


def compile_set(stage, paths, overlay=None):
    flags[:] = original if overlay is None else ["-I", str(overlay), *original]
    return [sweep.compile_one((name, clean, u, str(out / stage / name),
                               str(out / "sdk"), dirs, excluded)) for u in paths]


baseline = compile_set("base", units)
assert sum(r["status"] == "ok" for r in baseline) == 2, baseline
assert sum(r.get("missing_header") == "types_internal.h" for r in baseline) == 11
overlay = root / "overlay"
results = compile_set("obj", units, overlay)
passed = [r["unit"] for r in results if r["status"] == "ok"]
assert len(passed) >= 8 and all(r["unit"] in passed for r in baseline if r["status"] == "ok"), results

# Compare to the pinned L06 data independently of the header's own assertions.
facts = json.loads((root / "l06.json").read_text())
sizes = facts["sizes"]
checks = {"sizeof(struct pthread_s)": sizes["pthread_t"],
          "offsetof(struct pthread_s, cleanup_stack)": sizes["pthread_cleanup_stack_offset"],
          "offsetof(struct pthread_s, tsd)": sizes["tsd_offset"],
          "sizeof(struct _pthread_registration_data)": facts["registration"]["size"]}
for field in ("tsd_offset", "mach_thread_self_offset"):
    checks[f"offsetof(struct _pthread_registration_data, {field})"] = facts["registration"][field + "_field"]
for key, size in sizes.items():
    if key.endswith("_t") and key != "pthread_t":
        checks[f"sizeof({key})"] = size
probe = Path(clean) / "src/layout.c"
probe.write_text('#include "internal.h"\n' + "".join(
    f'_Static_assert({expr} == {n}, "L06 {expr}");\n' for expr, n in checks.items()))
layout, = compile_set("layout", ["src/layout.c"], overlay)
assert layout["status"] == "ok", layout

mutant = root / "mutant"
mutant.mkdir()
header = (overlay / "types_internal.h").read_text()
assert header.count("void *tsd[") == 1
(mutant / "types_internal.h").write_text(header.replace("void *tsd[", "long shift; void *tsd["))
flags[:] = ["-I", str(mutant), "-I", str(overlay), *original]
failure = sweep.compile_one((name, clean, "src/pthread_cwd.c", str(out / "negative" / name),
                             str(out / "sdk"), dirs, excluded))
error = failure["error"].replace(str(root), ".")
assert failure["status"] == "fail" and "static assertion failed" in error and "pthread_s.tsd" in error, failure
print(json.dumps(dict(target=sweep.TARGET, sha256=digest, excluded=denied,
                      compiler=subprocess.check_output([sweep.CC, "--version"], text=True).splitlines()[0],
                      baseline=2, compiled=len(passed), units=results, l06=checks, mutant=error), indent=2))
