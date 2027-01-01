"""Host-only grading controls. These do not count as guest outcomes."""
import json
from pathlib import Path
from unittest.mock import patch

import run

stdio, strings, probe = [list(run.grade.cases(n)) for n in run.sizes]
assert list(map(len, (stdio, strings, probe))) == [111, 211, 20]
assert [s[0][0] for s in (stdio, strings, probe)] == [
    "pf.trunc", "strtod.hex.eighth", "empty-no-args"]


def boot(stdout=b"", stderr=b"", code=0):
    return True, stdout, stderr, f"T0 EXIT 1 {code}", []


for case in probe:
    ref = case[2]
    end = "SIGNAL" if ref["signal"] else "EXIT"
    terminal = f"T0 {end} 1 {ref['signal'] or ref['exit']}"
    result = True, bytes.fromhex(ref["stdout_hex"]), bytes.fromhex(ref["stderr_hex"]), terminal, []
    assert run.classify("probe", *case, result) == "pass"
    assert run.classify("probe", *case, (True, result[1]+b"x", *result[2:])) == "fail"

missing = boot(stderr=b"open data.bin: errno 2: No such file or directory\n", code=2)
fixture = next(c for c in probe if c[0] == "normal-open-fixture")
assert run.classify("probe", *fixture, missing) == "fail"
assert run.control("missing", fixture[0], missing)
assert not run.control("missing", fixture[0], boot())

sample = Path("runtime/libc-stdio/evidence/trixie")
for file, state, code in [("glibc", "pass", 0), ("neg-snprintf", "fail", 1)]:
    head, row = map(json.loads, (sample/(file+".jsonl")).read_text().splitlines()[:2])
    head["label"] = "L05"
    counts = {"pass": 1-code, "fail": code, "skip": 0, "error": 0}
    payload = "\n".join(map(json.dumps, [head, row, dict(summary=counts)])).encode()
    result = boot(payload, code=code)
    assert run.classify("stdio", *stdio[0], result) == state
    assert run.control("mutant", "pf.trunc", result) == bool(code)
    assert run.classify("stdio", *stdio[1], result) == "fail"
    assert run.classify("stdio", *stdio[0], (*result[:-1], ["unsupported"])) == "unsupported"

good = boot(b"PASS strtod.hex.eighth iso L05\nL05-4 unnamed: pass=1 fail=0 unavailable=0\n")
assert run.classify("strings", *strings[0], good) == "pass"
assert run.classify("strings", *strings[1], good) == "fail"
assert run.classify("strings", *strings[0], boot(good[1]+b"extra")) == "fail"
with patch.object(run.grade, "boot", side_effect=[good, boot()]):
    assert run.measure("strings", 0, strings[0])["status"] == "flaky"
print("Host grader controls passed")
