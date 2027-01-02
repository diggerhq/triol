# SPDX-License-Identifier: Apache-2.0
"""Reuse the pinned 13-unit replay, including I01 filtering and L06 size probe."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import runpy
import subprocess

capture = StringIO()
with redirect_stdout(capture):
    base = runpy.run_path("overlay/replay.py")
report = json.loads(capture.getvalue())
assert report["compiled"] == 8, report
compile_set = base["compile_set"]
sync = Path("sync").resolve()
overlay = base["overlay"]
# compile_set prepends -I overlay. Force the adapter before any public typedefs.
base["original"][:0] = ["-I", str(sync), "-include", "sync.h"]
results = compile_set("sync-obj", base["units"], overlay)
passed = {r["unit"] for r in results if r["status"] == "ok"}
required = {f"src/pthread_{kind}.c" for kind in ("mutex", "cond", "rwlock")}
assert set(base["passed"]) | required <= passed, results
layout, = compile_set("sync-layout", ["src/layout.c"], overlay)
assert layout["status"] == "ok", layout

# Compile the corresponding offsets independently against L06's own declarations.
offsets = {
    "struct l06_mutex": {"sig": 0, "lock": 8, "type": 12, "count": 16},
    "struct l06_mutexattr": {"type": 8},
    "struct l06_cond": {"sig": 0, "seq": 8},
    "pthread_rwlock_t": {"__sig": 0},
}
probe = '#include "runtime/libpthread/src/internal.h"\n' + "".join(
    f'_Static_assert(__builtin_offsetof({t}, {f}) == {n}, "{t}.{f}");\n'
    for t, fields in offsets.items() for f, n in fields.items())
subprocess.run([base["sweep"].CC, "--target=" + report["target"], "-nostdinc",
                "-Iruntime/libpthread/include", "-x", "c", "-fsyntax-only", "-"],
               input=probe, text=True, check=True)

# Move the lock before the sequence array, preserving total storage.
header = (sync / "sync.h").read_text()
before = "unsigned c_seq[3];\n    os_unfair_lock lock;"
assert header.count(before) == 1
(sync / "shift.h").write_text(header.replace(before, "os_unfair_lock lock;\n    unsigned c_seq[3];"))
base["original"][3] = "shift.h"
failure, = compile_set("shift", ["src/pthread_cond.c"], overlay)
error = failure.get("error", "").replace(str(Path.cwd()), ".")
assert failure["status"] == "fail" and "static assertion failed" in error and "pthread_cond_t.c_seq" in error, failure
print(json.dumps(dict(target=report["target"], compiler=report["compiler"],
                      sha256=report["sha256"], excluded=report["excluded"],
                      baseline=report["compiled"], compiled=len(passed), units=results,
                      l06=offsets, sizes=base["sizes"], mutant=error), indent=2))
