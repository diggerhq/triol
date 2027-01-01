# SPDX-License-Identifier: Apache-2.0
"""Run the pinned predecessor, then reuse the same filtered sources and compiler."""
import contextlib
import io
import json
from pathlib import Path
import runpy
import shutil
import sys

spi = Path(__file__).resolve().parent
sys.path.insert(0, str(spi))
from compose import compose

root = Path.cwd()
with contextlib.redirect_stdout(io.StringIO()) as log:
    prior = runpy.run_path("overlay/replay.py")
baseline = json.loads(log.getvalue())
overlay = root / "overlay"
profile = root / "extended"
compose(overlay, profile)


def compile_units(stage, paths, units):
    prior["flags"][:] = [arg for path in paths for arg in ("-I", str(path))] + prior["original"]
    return [
        prior["sweep"].compile_one(("libpthread", prior["clean"], unit,
                                    str(root / "out" / stage / "libpthread"),
                                    str(root / "out/sdk"), prior["dirs"], prior["excluded"]))
        for unit in units]


def successes(rows):
    return {r["unit"] for r in rows if r["status"] == "ok"}


units = prior["units"]
direct = compile_units("direct", [overlay, spi], units)
paths = [profile, overlay, spi]
extended = compile_units("extended", paths, units)
assert len(successes(baseline["units"])) == 8
assert successes(direct) >= successes(baseline["units"]), direct
assert successes(extended) >= successes(direct) | {"src/qos.c"}, extended
layout, = compile_units("layout_spi", paths, ["src/layout.c"])
assert layout["status"] == "ok", layout

# Omit the one-declaration spawn.h. The next candidate is libpthread's own
# pthread/spawn.h, exactly as in the original failure.
mutant = root / "no_attr"
shutil.copytree(spi, mutant, ignore=shutil.ignore_patterns("spawn.h"))
negative, = compile_units("negative_spi", [profile, overlay, mutant], ["src/qos.c"])
assert negative["status"] == "fail" and "pthread/spawn.h:64:" in negative["error"]
assert "unknown type name 'posix_spawnattr_t'" in negative["error"]

probe = Path(prior["clean"]) / "src/spi_probe.c"
probe.write_text("""#include <internal.h>
#include <mach/mach_sync_ipc.h>
#include <spawn_private.h>
_Static_assert(THREAD_SPECIAL_REPLY_PORT_ALL == 0, "all rights");
_Static_assert(sizeof(posix_spawnattr_t) == sizeof(void *), "opaque handle");
kern_return_t (*release_reply)(mach_port_name_t, thread_destruct_special_reply_port_rights_t)
    = thread_destruct_special_reply_port;
""")
mach, = compile_units("probe", [overlay, spi], ["src/spi_probe.c"])
assert mach["status"] == "ok", mach
print(json.dumps(dict(v=0, compiler=baseline["compiler"], target=baseline["target"],
                      sha256=baseline["sha256"], excluded=baseline["excluded"],
                      baseline=baseline["compiled"], direct=len(successes(direct)),
                      direct_errors=[r["error"] for r in direct if r["status"] == "fail"],
                      extended=len(successes(extended)), units=extended,
                      layout=layout, probe=mach, missing_attr=negative["error"]), indent=2))
