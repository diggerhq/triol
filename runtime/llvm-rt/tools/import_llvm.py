"""Apply I01 to the selected source directories of the verified release."""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parents[1]


def stage(out, source):
    pins = json.loads((HERE / "pins.json").read_text())
    spec = dict(name="llvm-runtimes", type="tarball", url=pins["tarball"]["url"],
                revision="sha256:" + pins["tarball"]["sha256"], approved_by=pins["approved_by"])
    # I01 fingerprints the Apache body before reaching the exception below it.
    spec["overrides"] = [dict(glob="libunwind/LICENSE.TXT", license=pins["license"],
                              evidence="LLVM Exceptions section of libunwind/LICENSE.TXT")]
    path = Path(out) / "import.json"
    path.write_text(json.dumps(spec))
    cmd = [sys.executable, "-IB", str(ROOT / "policy/imports/imports.py"), "--root", out]
    subprocess.run(cmd + ["import", str(path), "--source", source], check=True)
    dest = Path(out) / "third_party/llvm-runtimes"
    manifest = json.loads((dest / "PROVENANCE.json").read_text())["import"]
    if manifest["license_text_missing"] or manifest["tree_sha256"] != pins["tree_sha256"]:
        sys.exit("incomplete notices or extracted source tree differs from pin")
    return str(dest)
