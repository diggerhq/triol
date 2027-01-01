"""Host-only grading controls. These do not count as guest outcomes."""
import json
from contextlib import redirect_stdout
from io import StringIO
from tempfile import TemporaryDirectory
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

# A startup failure must not trigger any later boot or inflate row failures.
with TemporaryDirectory() as temp, patch.object(run, "out", Path(temp)):
    for name, cases in zip(run.sizes, (stdio, strings, probe)):
        (run.out/name).write_bytes(b"test only")
        (run.out/(name+".cases")).write_text(json.dumps([c[0] for c in cases]))
    stopped = False, b"", b"", "T0 FAULT 1 UNMAPPED", ["T0 UNSUPPORTED 1 _missing"]
    with patch.object(run, "launch") as launch, patch.object(run.grade, "boot", return_value=stopped) as mock:
        with redirect_stdout(StringIO()):
            assert not run.run()
        launch.assert_called_once_with("stdio")
        mock.assert_called_once_with("stdio-a", 0)
    report = json.loads((run.out/"report.json").read_text())
    counts = [s["counts"] for s in report["suites"].values()]
    assert sum(c["blocked"] for c in counts) == 341
    assert counts[0]["unsupported"] == 1
    assert all(c["status"] == "blocked" for c in report["controls"].values())
print("Host grader controls passed")
