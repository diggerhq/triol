#!/usr/bin/env python3
"""Replay I02-1 final drivers with a second explicit provider, in scratch."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from check import HERE, LIB, NAMES, inspect, policy_test, require

pinned, out = (Path(p).resolve() for p in sys.argv[1:])
sys.path.insert(0, str(pinned))
import relink as i02


def read_pin(path, digest):
    raw = path.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == digest, f"unexpected {path}")
    return json.loads(raw)


def bindings(image):
    result = set()
    listing = subprocess.check_output(["llvm-nm", "-um", image], text=True)
    for line in listing.splitlines():
        match = re.search(r"external (\S+)(.*)$", line)
        if match and match[1] in NAMES:
            require(match[2] == " (from libdarling_compat)", f"{image}: {line}")
            result.add(match[1])
    return result


i02.pins(out)
policy_test(out / "src/darling/src/external")
read_pin(pinned / "gaps.json", "62eb665d77e9c0e8cf7f9fb6eff99a484e2b5343844dafe07aeb263397af23a2")
before = read_pin(out / "gaps.json", "f3370bb05f51101e395d07dfc11e7ca18809635f841d1e7bc80f80d8d031efd1")
expected = {r["name"]: {m["symbol"] for m in r["missing"]} for r in before["rows"]}
require(set.union(*expected.values()) == NAMES, "L04-2 gap inventory changed")
dest = Path(tempfile.mkdtemp(dir=out, prefix="compat-"))
print(dest, flush=True)
build = out / "build"
kernel = i02.L04["build"](str(dest / "kernel"), None)
require(hashlib.sha256(Path(kernel).read_bytes()).hexdigest() ==
        "aecf76e26a81207e68cb034f82188dc981b6f7b01c8d6ff3419632d8f6cf0085", "wrong L04-2")
subprocess.run([HERE / "build.sh", kernel, dest], check=True)
inspect(dest / LIB)
drivers = i02.edges(build, [i02.image(n)["image"] for n in i02.NAMES])
control = dest / "control"
control.mkdir()
failed = resolved = 0
for name in i02.NAMES:
    driver = drivers[i02.image(name)["image"]]
    linked = i02.link(build, driver, name, control, kernel)
    gaps = set() if linked else i02.unresolved(control / (name + ".log"))
    require(gaps == expected[name], f"{name} baseline drift {gaps ^ expected[name]}")
    failed += not linked
    require(i02.link(build, driver + [str(dest / LIB)], name, dest, kernel), name)
    bound = bindings(dest / (name + ".dylib"))
    require(bound == gaps, f"{name} binding mismatch {bound ^ gaps}")
    resolved += len(bound)
    print(name, len(bound), "bound", "flat" if "-Wl,-flat_namespace" in driver else "two-level")
require((failed, resolved) == (7, 38), (failed, resolved))
print("PASS 7 -> 0 failures, 38 private imports bound")

mutant = dest / "without"
subprocess.run([HERE / "build.sh", kernel, mutant], env=dict(os.environ, DROP_SLEEP="1"), check=True)
driver = drivers[i02.image("libsystem_c")["image"]]
require(not i02.link(build, driver + [str(mutant / LIB)], "libsystem_c", mutant, kernel),
        "missing nanosleep linked")
missing = i02.unresolved(mutant / "libsystem_c.log")
require(missing == {"___darling_nanosleep"}, missing)
print("PASS removal restored only ___darling_nanosleep")
