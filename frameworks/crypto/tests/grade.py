import json
from pathlib import Path
import signal
import subprocess
import sys

vectors = json.loads(Path("tests/vectors.json").read_text())
assert vectors.pop("v") == 0
work = Path(sys.argv[1])


def mismatches(name):
    raw = subprocess.check_output([work / name])
    failed = []
    for label, value in vectors.items():
        expected = bytes.fromhex(value)
        if raw[:len(expected)] != expected:
            failed.append(label)
        raw = raw[len(expected):]
    assert not raw
    return failed


assert mismatches("probe") == []
print("PASS five public known-answer vectors")
assert mismatches("wrong") == ["aes128_cbc_sp800_38a"]
print("PASS CBC to ECB mutation fails only the CBC vector")
subprocess.run([work / "check"], check=True)
assert subprocess.run([work / "check", "md2"]).returncode == -signal.SIGILL
print("PASS unsupported MD2 traps on host")
