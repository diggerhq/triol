"""Keep a strict link failure separate from the inventory-only link."""
import json
from pathlib import Path
import re
import subprocess
import sys

import yaml

src = Path.cwd()
root = src.parents[1]
system = root / "system.tbd"
kernel = root / "kernel.tbd"
objects = sys.argv[1:]
link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
        "-Z", "--error-limit=0", "-o", src / "dash", *objects]
strict = subprocess.run([*link, system, kernel], stderr=subprocess.PIPE, text=True)
(src.parent / "strict.log").write_text(strict.stderr)
missing = set()
if strict.returncode:
    for line in strict.stderr.splitlines():
        if not line or line.startswith(">>>"):
            continue
        match = re.fullmatch(r"ld64\.lld: error: undefined symbol: (\w+)", line)
        if not match:
            raise SystemExit(line)
        missing.add(match[1])
    if not missing:
        raise SystemExit("strict link failed without symbol diagnostics")
    # lld may defer checking its lazy binder until all regular symbols resolve.
    doc = yaml.safe_load(system.read_text().replace("--- !tapi-tbd", "---"))
    symbols = doc["exports"][0]["symbols"]
    if "dyld_stub_binder" not in symbols:
        missing.add("dyld_stub_binder")
    symbols.extend(sorted(missing))
    overlay = src.parent / "inventory-only.tbd"
    overlay.write_text("--- !tapi-tbd\n" + yaml.safe_dump(doc, default_flow_style=None) + "...\n")
    subprocess.run([*link, overlay, kernel], check=True)

# Only the original, compared interfaces count toward export coverage.
audit = [Path(__file__).with_name("verifier.sh"), "--tbd", system, "--tbd", kernel, src / "dash"]
table = src.parent / "imports.json"
table.write_bytes(subprocess.check_output(audit))
subprocess.run([*audit, "--verify", table], check=True)
report = json.loads(table.read_bytes())
rows = report["imports"]
if {row["symbol"] for row in rows if not row["exported"]} != missing:
    raise SystemExit("inventory disagrees with strict link")
print(f"{len(rows)} imports, {len(missing)} missing", flush=True)

# Keep the image digest in the verified per-build report only. The shared
# baseline covers every row, including providers, images and export status.
del report["sha256"]
(src.parent / "inventory.json").write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
