"""Grade the diagnostic guest, including same-PID reuse and a refused launch."""

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path("integration/dynamic/tools").resolve()))
from diag import run, diag, images, inside, text_of, MAIN


def grade(challenge, lines):
    launches = [(int(row["pid"]), int(row["asid"])) for row in diag(lines, "LAUNCH")]
    assert launches == [(41, 1), (41, 3), (42, 4)]
    assert diag(lines, "FILES") == [{"launch": str(n), "open": "0"} for n in (1, 3, 4)]
    assert images(lines, 1)[0][MAIN] != images(lines, 3)[0][MAIN]
    expected = ["T0 BOOT 14"]
    for n, pid, gen in ((1, 41, 1), (2, None, None), (3, 41, 2), (4, 42, 3)):
        expected.append(f"T0 START {n}")
        if pid is None:
            expected.append(f"T0 FAULT {n} MISSING_DYLIB")
            assert not diag(lines, "SVC", n) and not diag(lines, "END", n)
        else:
            if gen > 1:
                expected.append(f"LIFE STALE {n} 41 {gen - 1}")
            expected.extend(
                [
                    f"LIFE ACTIVE {n} {pid} {gen} 22000201",
                    f"T0 DATA {n} 1 {challenge}",
                    f"T0 EXIT {n} 37",
                    f"LIFE CLEARED {n} {pid} {gen}",
                ]
            )
            (end,) = diag(lines, "END", n)
            assert int(end["pid"]) == pid and int(end["asid"]) == n
            assert int(end["released"]) > 0 and all(
                end[k] == "0" for k in ("frames", "tables", "left")
            )
            text = text_of(images(lines, n)[1], MAIN)
            queries = [x for x in diag(lines, "SVC", n) if x["x16"] in ("169", "170")]
            assert all(inside(int(x["site"], 16) - 4, text) and x["imm"] == "0x80"
                       and x["outcome"] == "Resume" for x in queries)
            errors = [0, 3, 14, 22, 0, 34, 0, 14, 22, 3] + ([3] if n == 3 else []) + [0]
            assert [(int(x["x16"]), int(x["x0"], 16), int(x["c"])) for x in queries] == [
                (169 if i < 7 else 170, e, int(e != 0)) for i, e in enumerate(errors)
            ]
            calls = [x for x in diag(lines, "SVC", n) if x["x16"] == "20"]
            assert len(calls) == 3 and all(int(x["x0"], 16) == pid for x in calls)
        expected.append(f"LIFE CLEAN {n} 0")
    expected.extend(["T0 CLEAN 0 0", "T0 END"])
    assert [x for x in lines if x.startswith(("T0 ", "LIFE "))] == expected


if __name__ == "__main__":
    elf = Path(
        "integration/dynamic/kernel/target/aarch64-unknown-none-softfloat/debug/tirol-dynamic"
    )
    # Keep the original debug stack budget and the unmapped page below it.
    symbols = {}
    for line in subprocess.check_output(["llvm-nm", elf], text=True).splitlines():
        fields = line.split()
        if len(fields) == 3 and fields[2] in {
            "__stack_top",
            "__stack_bottom",
            "__rw_end",
        }:
            symbols[fields[2]] = int(fields[0], 16)
    assert symbols["__stack_top"] - symbols["__stack_bottom"] == 0x20000
    assert symbols["__stack_bottom"] - symbols["__rw_end"] == 0x4000
    for boot in range(2):
        challenge, lines = run(elf, str(Path(sys.argv[1]) / f"lifetime-{boot}.log"))
        grade(challenge, lines)
        extra = lines.copy()
        extra.insert(lines.index("T0 START 2"), "TIROL DIAG LAUNCH pid=41 asid=2")
        controls = [("publication on refusal", extra)]
        for old, new in [
            ("x16=170", "x16=169"),
            ("x16=169", "x16=99"),
            ("c=1", "c=0"),
            ("FILES launch=3 open=0", "FILES launch=3 open=1"),
            ("FILES launch=4", "MISSING launch=4"),
            ("STALE 3 41 1", "STALE 3 41 2"),
            ("ACTIVE 3 41 2", "ACTIVE 3 41 1"),
            ("CLEARED 1", "SKIPPED 1"),
            ("CLEAN 2 0", "CLEAN 2 1"),
            ("22000201", "22000200"),
            ("frames=0", "frames=1"),
        ]:
            controls.append((old, [x.replace(old, new) for x in lines]))
        for label, altered in controls:
            try:
                grade(challenge, altered)
            except (AssertionError, ValueError):
                continue
            raise SystemExit(f"missed control {label}")
        print(
            f"PASS task lifetime, reuse, rollback and {len(controls)} transcript controls"
        )
