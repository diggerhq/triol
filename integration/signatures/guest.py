"""Grade the diagnostic guest, including same-PID reuse and a refused launch."""

import hashlib
import struct
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path("integration/dynamic/tools").resolve()))
from diag import run, diag, images, inside, text_of, MAIN, LIBSYSTEM


def expected_payload(image):
    # Parse the final signed fixture independently of the Rust verifier.
    cursor = 32
    commands = []
    for _ in range(struct.unpack_from("<I", image, 16)[0]):
        cmd, size = struct.unpack_from("<II", image, cursor)
        assert size >= 8
        if cmd == 0x1D:
            commands.append(struct.unpack_from("<II", image, cursor + 8))
        cursor += size
    ((offset, size),) = commands
    blob = image[offset:]
    assert len(blob) == size
    magic, length, count, kind, pos = struct.unpack_from(">5I", blob)
    assert (magic, length, count, kind) == (0xFADE0CC0, size, 1, 0)
    directory = blob[pos:]
    assert struct.unpack_from(">II", directory) == (0xFADE0C02, len(directory))
    assert directory[36:38] == bytes([32, 2])
    header = struct.pack(">II", 0, 16)
    return hashlib.sha256(directory).digest()[:20] + header + header + b"c06prog\0"


def grade(challenge, lines, payload, killed):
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
            _, segments = images(lines, n)
            text = text_of(segments, MAIN)
            ((va, stop),) = text
            assert stop - va == 16384
            (fetch,) = diag(lines, "FETCH", n)
            esr = int(fetch["esr"], 16)
            assert esr >> 26 == 0x20 and esr & 0x3F == 15
            assert fetch["elr"] == fetch["far"] and inside(int(fetch["far"], 16), text)
            fetch_index = next(
                i
                for i, line in enumerate(lines)
                if line.startswith(f"TIROL DIAG FETCH launch={n} ")
            )
            check_index = lines.index(f"LIFE CHECK {n} {va:#x}")
            assert (
                lines.index(f"LIFE ACTIVE {n} {pid} {gen} 22000201")
                < fetch_index
                < check_index
            )
            expected.append(f"LIFE NX {n} {va:#x}")
            if gen > 1:
                expected.append(f"LIFE STALE {n} 41 {gen - 1}")
            expected.append(f"LIFE ACTIVE {n} {pid} {gen} 22000201")
            expected.append(f"LIFE CHECK {n} {va:#x}")
            if n == killed:
                expected.extend(
                    [
                        f"LIFE KILL {n} CODESIGNING 2 Invalid Page",
                        f"T0 SIGNAL {n} 9",
                        f"LIFE INVALID {n} 23000200",
                    ]
                )
            else:
                expected.extend(
                    [
                        f"LIFE RX {n} {va:#x}",
                        f"T0 DATA {n} 1 {payload.hex()}",
                        f"T0 DATA {n} 1 {challenge}",
                        f"T0 EXIT {n} 37",
                    ]
                )
            expected.append(f"LIFE CLEARED {n} {pid} {gen}")
            (end,) = diag(lines, "END", n)
            assert int(end["pid"]) == pid and int(end["asid"]) == n
            assert int(end["released"]) > 0 and all(
                end[k] == "0" for k in ("frames", "tables", "left")
            )
            calls = diag(lines, "SVC", n)
            assert len(calls) == int(end["svcs"])
            if n == killed:
                (init,) = calls
                assert init["x16"] == "20" and int(init["x0"], 16) == pid
                assert inside(int(init["site"], 16) - 4, text_of(segments, LIBSYSTEM))
                assert (
                    lines.index(
                        next(
                            x
                            for x in lines
                            if x.startswith(f"TIROL DIAG SVC launch={n} ")
                        )
                    )
                    < fetch_index
                )
                expected.append(f"LIFE CLEAN {n} 0")
                continue
            first_query = next(
                i
                for i, line in enumerate(lines)
                if line.startswith(f"TIROL DIAG SVC launch={n} ") and "x16=169 " in line
            )
            assert lines.index(f"LIFE RX {n} {va:#x}") < first_query
            queries = [x for x in diag(lines, "SVC", n) if x["x16"] in ("169", "170")]
            assert all(
                inside(int(x["site"], 16) - 4, text)
                and x["imm"] == "0x80"
                and x["outcome"] == "Resume"
                for x in queries
            )
            errors = [0, 3, 14, 22, 0, 34, 0, 14, 22, 3] + ([3] if n == 3 else []) + [0]
            assert [
                (int(x["x16"]), int(x["x0"], 16), int(x["c"])) for x in queries
            ] == [(169 if i < 7 else 170, e, int(e != 0)) for i, e in enumerate(errors)]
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
    payload = expected_payload(
        (Path(sys.argv[1]) / "images/c06prog.signed").read_bytes()
    )
    killed = int(sys.argv[2])
    for boot in range(2):
        challenge, lines = run(elf, str(Path(sys.argv[1]) / f"lifetime-{boot}.log"))
        grade(challenge, lines, payload, killed)
        extra = lines.copy()
        extra.insert(lines.index("T0 START 2"), "TIROL DIAG LAUNCH pid=41 asid=2")
        controls = [("publication on refusal", extra)]
        for label, lo, hi in [
            ("CDHash", 0, 20),
            ("short header", 20, 28),
            ("identity header", 28, 36),
            ("identity", 36, 44),
        ]:
            bad = payload[:lo] + bytes(hi - lo) + payload[hi:]
            controls.append(
                (label, [x.replace(payload.hex(), bad.hex()) for x in lines])
            )
        if killed:
            for key in ["KILL", "SIGNAL", "INVALID"]:
                controls.append((key, [x.replace(key, "missing") for x in lines]))
            rx = lines.copy()
            rx.insert(lines.index(f"T0 SIGNAL {killed} 9"), f"LIFE RX {killed} 0x0")
            controls.append(("execute after denial", rx))
        for old, new in [
            ("LIFE CHECK", "LIFE SKIP"),
            ("LIFE RX", "LIFE NX"),
            ("DIAG FETCH", "DIAG ABSENT"),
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
                grade(challenge, altered, payload, killed)
            except (AssertionError, ValueError, StopIteration):
                continue
            raise SystemExit(f"missed control {label}")
        print(
            f"PASS corruption launch={killed}, task lifetime, reuse, rollback and {len(controls)} transcript controls"
        )
