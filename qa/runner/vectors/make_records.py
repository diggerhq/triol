"""Regenerate the committed example records (fixed seed) from the mock guest.

    python3 -m qa.runner.vectors.make_records   # from the repository root
"""
import json
from pathlib import Path
import sys

from qa.runner import t0

HERE = Path(__file__).resolve().parent
PICK = ("success", "boot_only_starter_kernel", "wrong_challenge", "stale_challenge",
        "duplicate_exit", "truncated_record", "panic_record", "excessive_chatter")


def main():
    cases = {c["name"]: c for c in json.loads((HERE / "t0_cases.json").read_text())["cases"]}
    out = HERE / "records"
    out.mkdir(exist_ok=True)
    for name in PICK:
        script = out / f".{name}.steps.json"
        script.write_text(json.dumps(cases[name]["steps"]))
        target = out / f"{name}.json"
        target.unlink(missing_ok=True)
        cmd = [sys.executable, "-I", "qa/runner/mock_guest.py", str(script.relative_to(Path.cwd())),
               "{challenge}", str(cases[name]["chunk"])]
        rec = t0.run(cmd, target, timeout=1.5, seed=bytes(range(32)),
                     stale=["00112233445566778899aabbccddeeff"],
                     profile={"name": "mock-guest", "case": name})
        script.unlink()
        print(name, rec["verdict"]["class"], rec["verdict"]["reason"])


if __name__ == "__main__":
    main()
