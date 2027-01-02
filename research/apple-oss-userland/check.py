"""Offline controls on a completed local build, leaving the original intact."""
import json
import os
from pathlib import Path
import runpy
import shutil
import sys
import tempfile
from unittest.mock import patch

spike = runpy.run_path(str(Path(__file__).with_name("spike.py")))
verify = spike["verify"]


def reject(directory, reason):
    try:
        verify(directory)
    except ValueError as error:
        if str(error) != reason:
            raise
        print("PASS rejected", error)
    else:
        raise SystemExit("accepted invalid evidence: " + reason)


source = Path(sys.argv[1]).resolve()
verify(source)
print("PASS recorded build and artifact hashes")
with tempfile.TemporaryDirectory() as tmp:
    host = Path(tmp).resolve()
    (host / "stdlib.h").write_text('#error "host header leaked"\n')
    # C_INCLUDE_PATH is invisible to the old C++-only preflight.
    with patch.dict(os.environ, C_INCLUDE_PATH=str(host)):
        try:
            spike["check_toolchain"]()
        except ValueError as error:
            if str(host) not in str(error):
                raise
            print("PASS rejected C-only host include path")
        else:
            raise SystemExit("accepted host C headers")

for library, missing in (("Libc", "Libc-bsearch.o"), ("libplatform", "libplatform-getenv.o")):
    with tempfile.TemporaryDirectory() as tmp:
        copy = Path(tmp)
        table = json.loads((source / "table.json").read_text())
        for rel in table["artifacts"]:
            if rel != missing:
                (copy / rel).parent.mkdir(exist_ok=True)
                shutil.copyfile(source / rel, copy / rel)
        # Remove the object even from the claimed input list.
        row = next(row for row in table["libraries"] if row["name"] == library)
        row["build"] = "pass"
        original = table["artifacts"].pop(missing)
        (copy / "table.json").write_text(json.dumps(table))
        reject(copy, "missing artifact: " + missing)
        shutil.copyfile(source / missing, copy / missing)
        table["artifacts"][missing] = original
        (copy / "table.json").write_text(json.dumps(table))
        reject(copy, "release probe differs from recorded evidence")
