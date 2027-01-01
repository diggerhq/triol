"""Exercise the public check against temporary mutations of real inputs."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def reject(option, data, diagnostic):
    with tempfile.TemporaryDirectory() as scratch:
        path = Path(scratch) / "mutation.json"
        path.write_text(json.dumps(data))
        run = subprocess.run([sys.executable, "-IB", "audit.py", option, path],
                             capture_output=True, text=True)
        if run.returncode != 1 or diagnostic not in run.stderr or not run.stderr.startswith("FAIL:"):
            raise SystemExit(f"Expected rejection naming {diagnostic}, got {run}")
        print("Rejected:", run.stderr.strip())


table = json.loads(Path("table.json").read_text())
cf = next(k for k in table["map"] if k.endswith("/CoreFoundation"))
files = table["map"][cf]["files"]
gpl = next(p for p in files if files[p] == "GPL-3.0-or-later")
apsl = next(p for p in files if files[p] == "APSL-2.0")
files[gpl] = "APSL-2.0"
reject("--table", table, gpl)
# Even a swap preserving the histogram and top-level label must fail.
files[apsl] = "GPL-3.0-or-later"
reject("--table", table, min(gpl, apsl))
source = json.loads(Path("../userland-choice/license-map.json").read_text())
source["map"][cf]["licence"] = "AGPL-3.0-only"
reject("--map", source, "CoreFoundation")
