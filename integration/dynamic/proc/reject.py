"""Only accept the named first divergence. A broken build or timeout never counts."""
import json
import sys

with open(sys.argv[1]) as stream:
    record = json.load(stream)
expected = sys.argv[2]
verdict = record["verdict"]
serial = b"".join(bytes.fromhex(h) for kind, _, h in record["events"] if kind == "serial")
lines = [s for s in serial.decode("ascii").splitlines() if s.startswith("T0 ")]
if verdict["class"] != "guest_failure" or lines[:3] != ["T0 BOOT 14", "T0 START 1", expected]:
    sys.exit(f"expected {expected}, got {lines} ({verdict})")
