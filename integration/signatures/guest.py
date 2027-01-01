"""Grade the diagnostic guest, including same-PID reuse and a refused launch."""

import hashlib
import json
import struct
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path("integration/dynamic/tools").resolve()))
from diag import LIBSYSTEM, MAIN, diag, images, inside, run, text_of

REFERENCE = json.loads(Path(__file__).with_name("reference.json").read_text())
STATUS = REFERENCE["plain_adhoc_status"]
DAMAGE = REFERENCE["damaged_text"]
ERRNO = REFERENCE["errno"]


ORDINARY = ("enforce-main", "linker", "runtime", "default")


def expected_payload(image, status=STATUS):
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
    return (
        hashlib.sha256(directory).digest()[:20]
        + header
        + header
        + b"c06prog\0"
        + bytes([0xA5]) * 16
        + struct.pack("<I", int(status, 16))
    )


def checked_fetch(lines, n, pid, gen):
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
        lines.index(f"LIFE ACTIVE {n} {pid} {gen} {STATUS}") < fetch_index < check_index
    )
    return segments, text, va, fetch_index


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
            segments, text, va, fetch_index = checked_fetch(lines, n, pid, gen)
            expected.append(f"LIFE NX {n} {va:#x}")
            if gen > 1:
                expected.append(f"LIFE STALE {n} 41 {gen - 1}")
            expected.append(f"LIFE ACTIVE {n} {pid} {gen} {STATUS}")
            expected.append(f"LIFE CHECK {n} {va:#x}")
            if n == killed:
                expected.extend(
                    [
                        f"LIFE KILL {n} {DAMAGE['namespace']} {DAMAGE['code']} {DAMAGE['description']}",
                        f"T0 SIGNAL {n} {DAMAGE['signal']}",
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
            errors = (
                [
                    0,
                    3,
                    14,
                    ERRNO["short_cdhash"],
                    0,
                    34,
                    0,
                    0,
                    0,
                    0,
                    0,
                    ERRNO["team_id"],
                    ERRNO["short_blob"],
                    ERRNO["unknown"],
                    14,
                    22,
                    3,
                ]
                + ([3] if n == 3 else [])
                + [0]
            )
            assert [
                (int(x["x16"]), int(x["x0"], 16), int(x["c"])) for x in queries
            ] == [
                (169 if i < 14 else 170, e, int(e != 0)) for i, e in enumerate(errors)
            ]
            calls = [x for x in diag(lines, "SVC", n) if x["x16"] == "20"]
            assert len(calls) == 3 and all(int(x["x0"], 16) == pid for x in calls)
        expected.append(f"LIFE CLEAN {n} 0")
    expected.extend(["T0 CLEAN 0 0", "T0 END"])
    assert [x for x in lines if x.startswith(("T0 ", "LIFE "))] == expected


def grade_queue(challenge, lines, payload, case):
    ordinary = case in ORDINARY
    expected = ["T0 BOOT 14"]
    for n in range(1, 5):
        expected.append(f"T0 START {n}")
        if case == "default":
            reason = (
                "MISSING_DYLIB"
                if n == 3
                else "FIXUP_BOUNDS"
                if n == 4
                else "UNSUPPORTED_COMMAND"
            )
            expected.append(f"T0 FAULT {n} {reason}")
        elif not ordinary and n in (1, 3):
            why = {
                "tampered": "signature preflight denied",
                "duplicate": "signature command",
                "outside": "signature command",
                "malformed": "signature command",
                "unmarked": "unsupported signing profile",
                "unknown": "unsupported signing profile",
                "xml": "entitlement policy unavailable",
                "der": "entitlement policy unavailable",
            }[case]
            (refusal,) = [
                x for x in lines if x.startswith(f"TIROL DIAG REFUSED launch={n} ")
            ]
            assert (
                'pages=0 Load(Image { image: "/bin/c06prog", why: "' + why + '" })'
                in refusal
            )
            assert not any(diag(lines, k, n) for k in ["FETCH", "SVC", "END", "FILES"])
            expected.append(f"T0 FAULT {n} IMAGE_MISMATCH")
        elif ordinary and n > 2:
            reason = "MISSING_DYLIB" if n == 3 else "FIXUP_BOUNDS"
            expected.append(f"T0 FAULT {n} {reason}")
        else:
            if not ordinary:
                gen = n // 2
                _, _, va, _ = checked_fetch(lines, n, n, gen)
                expected.append(f"LIFE NX {n} {va:#x}")
                if n == 4:
                    expected.append("LIFE STALE 4 2 1")
                expected.extend(
                    [
                        f"LIFE ACTIVE {n} {n} {gen} {STATUS}",
                        f"LIFE CHECK {n} {va:#x}",
                        f"LIFE RX {n} {va:#x}",
                    ]
                )
            expected.extend(
                [
                    f"T0 DATA {n} 1 {payload.hex()}",
                    f"T0 DATA {n} 1 {challenge}",
                    f"T0 EXIT {n} 37",
                ]
            )
            if not ordinary:
                (end,) = diag(lines, "END", n)
                assert all(end[k] == "0" for k in ("frames", "tables", "left"))
                assert diag(lines, "FILES", n) == [{"launch": str(n), "open": "0"}]
                assert int(end["pid"]) == int(end["asid"]) == n
                assert int(end["released"]) > 0
                expected.append(f"LIFE CLEARED {n} {n} {gen}")
        if not ordinary:
            expected.append(f"LIFE CLEAN {n} 0")
    expected.extend(["T0 CLEAN 0 0", "T0 END"])
    if ordinary:
        assert lines[lines.index("T0 BOOT 14") :] == expected
    else:
        assert [x for x in lines if x.startswith(("T0 ", "LIFE "))] == expected
        assert [(x["pid"], x["asid"]) for x in diag(lines, "LAUNCH")] == [
            ("2", "2"),
            ("4", "4"),
        ]
        assert images(lines, 2)[0][MAIN] != images(lines, 4)[0][MAIN]


def refusal_controls(challenge, lines, payload, case):
    # Mutate the actual boot one record at a time, keeping all other evidence.
    def reject(label, altered):
        try:
            grade_queue(challenge, altered, payload, case)
        except (AssertionError, ValueError, StopIteration):
            return
        raise SystemExit(f"{case} accepted {label}")

    count = 0
    for n in (1, 3):
        at = lines.index(f"T0 START {n}") + 1
        for record in (
            f"LIFE ACTIVE {n} {n} 1 {STATUS}",
            f"LIFE RX {n} 0x100000000",
            f"LIFE CLEAN {n} 1",
        ):
            reject(f"extra {record}", lines[:at] + [record] + lines[at:])
            count += 1
    for i, record in enumerate(lines):
        if record.startswith(
            (
                "T0 ",
                "LIFE ",
                "TIROL DIAG FETCH ",
                "TIROL DIAG END ",
                "TIROL DIAG FILES ",
                "TIROL DIAG REFUSED ",
                "TIROL DIAG LAUNCH ",
            )
        ):
            reject(f"missing {record}", lines[:i] + lines[i + 1 :])
            count += 1
        if record.startswith("LIFE CHECK "):
            swapped = lines.copy()
            swapped[i], swapped[i + 1] = swapped[i + 1], swapped[i]
            reject(f"late {record}", swapped)
            count += 1
    print(f"PASS {case} rejected {count} transcript controls")


if __name__ == "__main__":
    elf = Path(sys.argv[1]) / "target/aarch64-unknown-none-softfloat/debug/tirol-dynamic"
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
    profile = sys.argv[2] if sys.argv[2] in ("linker", "runtime") else "signed"
    status = STATUS if profile == "signed" else REFERENCE[profile + "_status"]
    payload = expected_payload(
        (Path(sys.argv[1]) / ("images/c06prog." + profile)).read_bytes(), status
    )
    if not sys.argv[2].isdigit():
        case = sys.argv[2]
        challenge, lines = run(elf, str(Path(sys.argv[1]) / f"{case}.log"))
        grade_queue(challenge, lines, payload, case)
        if case in ("enforce-main", "linker", "runtime"):
            for label, bad in [
                ("status", payload[:-4] + bytes(4)),
                ("CDHash", bytes(20) + payload[20:]),
            ]:
                try:
                    grade_queue(challenge, lines, bad, case)
                except AssertionError:
                    continue
                raise SystemExit(f"{case} accepted wrong {label}")
        if case not in ORDINARY:
            refusal_controls(challenge, lines, payload, case)
        print(f"PASS queue {case}")
        sys.exit(0)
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
            ("XML sentinel", 44, 52),
            ("DER sentinel", 52, 60),
            ("audit status", 60, 64),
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
