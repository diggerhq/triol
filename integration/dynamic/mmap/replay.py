"""L05-6-2 minimal replay, plus an independent diagnostic boot."""
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, ".")
import run

run.launch("stdio")
boots = [run.grade.boot("stdio", 0) for _ in range(2)]
for result in boots:
    print(result, flush=True)
assert boots[0] == boots[1]
assert not any("bsd_197" in line for line in boots[0][-1])

# diag emits extra records, so the strict grader must reject that build.
code = Path("launch_case.py").read_text()
assert code.count('"--locked"') == 1
Path("diag.py").write_text(code.replace('"--locked"', '"--locked", "--features", "diag"'))
subprocess.run([sys.executable, "-I", "diag.py", "images/stdio"], check=True)
try:
    run.grade.boot("stdio-diag", 0)
except (ValueError, AssertionError):
    lines = Path("images/stdio-diag-0.log").read_text().splitlines()
    print(*lines, sep="\n")
    assert run.grade.parse([line for line in lines if line.startswith("T0 ")]) == boots[0]
    stats, = [line for line in lines if line.startswith("TIROL DIAG MMAP ")]
    assert re.fullmatch(r"TIROL DIAG MMAP mapped=([1-9]\d*) unmapped=\1 left=0", stats)
else:
    raise AssertionError("diagnostic records accepted by strict grader")
