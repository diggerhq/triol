"""Compare the reported Mac observations with a local build of the pinned K08 PR."""

import json
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
K08 = "d0c7e3f3aad6629f4d36fc9fc0656d94a127ed08"


def compare(rows, queries):
    if len(rows) != 5 or len(queries) != 5:
        raise ValueError("expected five query results")
    for row, query in zip(rows, queries):
        op, size, changed, zero, mask, flags = row.split()
        # K08 Result::Ok maps to success. errno was cleared before each Mac call.
        expected = {
            "op": int(op),
            "size": int(size),
            "changed": int(changed),
            "zero": int(zero),
            "head_mask": int(mask),
            "rc": 0,
            "errno": 0,
        }
        if flags != "-":
            expected["flags"] = flags
        if expected != query:
            raise ValueError(f"mismatch for op {op}, size {size}")


def main():
    queries = json.loads((HERE / "adhoc.json").read_text())["queries"]
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        archive = work / "source.tar"
        lib = work / "libtirol_codesign.rlib"
        exe = work / "compare"
        subprocess.run(
            ["git", "archive", "-o", archive, K08, "kernel/codesign/src"],
            cwd=ROOT,
            check=True,
        )
        subprocess.run(["tar", "xf", archive], cwd=work, check=True)
        subprocess.run(
            [
                "rustc",
                "--edition=2021",
                "--crate-type=lib",
                "--crate-name",
                "tirol_codesign",
                "kernel/codesign/src/lib.rs",
                "-o",
                lib,
            ],
            cwd=work,
            check=True,
        )
        subprocess.run(
            [
                "rustc",
                "--edition=2021",
                HERE / "compare.rs",
                "--extern",
                f"tirol_codesign={lib}",
                "-o",
                exe,
            ],
            cwd=ROOT,
            check=True,
        )
        images = work / "images"
        subprocess.run(["sh", HERE.parent / "build.sh", images], cwd=ROOT, check=True)
        rows = subprocess.check_output(
            [exe, images / "c06prog.signed"], text=True
        ).splitlines()
    compare(rows, queries)
    controls = 0
    for i, query in enumerate(queries):
        for field in query:
            altered = [q.copy() for q in queries]
            altered[i][field] = "00000000" if field == "flags" else query[field] + 1
            try:
                compare(rows, altered)
            except ValueError:
                controls += 1
            else:
                raise AssertionError(f"accepted changed query {i} field {field}")
    print(f"PASS K08 {K08[:8]} host comparison, 5 queries, {controls} controls")


if __name__ == "__main__":
    main()
