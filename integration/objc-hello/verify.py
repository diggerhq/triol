"""Separate guest observations from the host-only comparator control."""
import json
from pathlib import Path
import sys

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parents[1]))
from qa.runner.t0 import Judge

path = Path(sys.argv[1])
if path.is_file():
    v = json.loads(path.read_text())["verdict"]
    if (v["class"] != "guest_failure" or v["reason"] != "unexpected_record"
            or not v["detail"].startswith("got 'T0 FAULT 1 FLAT_LOOKUP_ORDINAL', want 'T0 DATA 1 1 ")):
        sys.exit("Unexpected guest failure")
    sys.exit(0)

boots = [json.loads(p.read_text()) for p in path.glob("good-*.json")]
assert len({b["challenge"] for b in boots}) == 3
assert len({b["profile"]["elf_sha256"] for b in boots}) == 1
wrong = json.loads((path / "wrong-1.json").read_text())
assert wrong["profile"]["elf_sha256"] != boots[0]["profile"]["elf_sha256"]

good_lines = json.loads((here / "good.json").read_text())
wrong_lines = json.loads((here / "wrong.json").read_text())
judge = Judge(bytes(16), good_lines)
control = ("\n".join(wrong_lines) + "\n").encode()
if wrong["verdict"]["status"] == "pass":
    control = b"".join(bytes.fromhex(h) for kind, _, h in wrong["events"] if kind == "serial")
result = judge.feed("serial", control)
assert result and "62617365" in result["detail"] and "5469726f6c" in result["detail"], result
print("Comparator rejected base instead of Tirol:", result["detail"])
