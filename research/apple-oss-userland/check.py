"""Offline controls on a completed local build, leaving the original intact."""
import json
from pathlib import Path
import runpy
import shutil
import sys
import tempfile

verify = runpy.run_path(str(Path(__file__).with_name("spike.py")))["verify"]
source = Path(sys.argv[1]).resolve()
verify(source)
print("PASS recorded build and artifact hashes")
with tempfile.TemporaryDirectory() as tmp:
    copy = Path(tmp)
    table = json.loads((source / "table.json").read_text())
    missing = "libplatform-getenv.o"
    for rel in table["artifacts"]:
        if rel != missing:
            (copy / rel).parent.mkdir(exist_ok=True)
            shutil.copyfile(source / rel, copy / rel)
    # A false claim with the missing object omitted even from the manifest.
    table["libraries"][next(i for i, row in enumerate(table["libraries"])
                            if row["name"] == "libplatform")]["build"] = "pass"
    del table["artifacts"][missing]
    (copy / "table.json").write_text(json.dumps(table))
    try:
        verify(copy)
    except ValueError as error:
        if str(error) != "missing artifact: " + missing:
            raise
        print("PASS rejected", error)
    else:
        raise SystemExit("accepted an incomplete artifact")
    shutil.copyfile(source / missing, copy / missing)
    table["artifacts"][missing] = json.loads((source / "table.json").read_text())["artifacts"][missing]
    (copy / "table.json").write_text(json.dumps(table))
    try:
        verify(copy)
    except ValueError as error:
        if "differs from recorded evidence" not in str(error):
            raise
        print("PASS rejected full library claim for subset")
    else:
        raise SystemExit("accepted an unsupported build claim")
