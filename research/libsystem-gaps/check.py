"""Offline snapshot checks. Optionally compare actual guest binaries as well."""
import io
import json
from pathlib import Path
import shutil
import sys
import tempfile

from gaps import HERE, SYSTEM, PREFIX, imports, report


def render(inputs, data):
    buf = io.StringIO()
    report(inputs, data, buf)
    return buf.getvalue()


data = HERE / "data"
inputs = json.loads((data / "inputs.json").read_text())["imports"]
expected = (HERE / "gaps.tsv").read_text()
assert render(inputs, data) == expected
rows = {tuple(row[:2]): row[2:] for row in
        (line.split("\t") for line in expected.splitlines()[1:])}
assert len(rows) == sum(map(len, inputs.values()))
assert rows["four", "_pthread_join"] == [
    SYSTEM, PREFIX + "libsystem_pthread.dylib", "PR #211", "L06", "no re-export"]
assert rows["jq", "__DefaultRuneLocale"][2:] == ["PR #229", "L05", "no re-export"]
assert rows["jq", "_memcpy"][2] == "missing"  # #229 reexport only
assert rows["dash", "_malloc"][2] == "PR #193"
assert rows["dispatch_after", "_dispatch_time"][2] == "PR #235"
assert rows["probe", "_c06_pid_seen"][0] == "/usr/lib/libc06.dylib"
assert rows["dispatch_after", "__Block_object_assign"][-1].startswith("flat lookup")
assert len(inputs["jq"]) == 135 and len(inputs["dash"]) == 89
print(f"PASS {len(rows)} imports in {len(inputs)} guests")

with tempfile.TemporaryDirectory() as work:
    temp = Path(work) / "data"
    shutil.copytree(data, temp)
    pthread = temp / "libsystem_pthread.tbd"
    pthread.write_text(pthread.read_text().replace("_pthread_join,", ""))
    demand = {"four": [("_pthread_join", SYSTEM)]}
    assert "\tmissing\tL06\tno re-export\n" in render(demand, temp)
    print("PASS removed _pthread_join becomes missing")
    malloc = temp / "libsystem_malloc.tbd"
    malloc.write_text(malloc.read_text().replace("_calloc,", "_calloc, _pthread_join,"))
    assert "missing\tL06\tno re-export (wrong dylib: /usr/lib/system/libsystem_malloc.dylib)" in render(demand, temp)
    print("PASS wrong provider cannot satisfy _pthread_join")
    malloc.write_text(malloc.read_text().replace("libsystem_malloc.dylib", "libwrong.dylib"))
    try:
        render(demand, temp)
    except ValueError as exc:
        assert "wrong dylib" in str(exc)
    else:
        raise AssertionError("renamed install name accepted")

if sys.argv[1:]:
    images = [Path(p) for p in sys.argv[1:]]
    real = {p.name: imports(p) for p in images}
    assert render(real, data) == render({name: inputs[name] for name in real}, data)
    print(f"PASS binary replay {', '.join(real)}")
