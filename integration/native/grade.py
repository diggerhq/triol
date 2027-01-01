"""Local independent transcript checks. Never emit guest bytes or diagnostic lines."""

import json


def check(value, reason):
    if not value:
        raise ValueError(reason)


def grade(lines, expected, diag, images, stdin=b"", observed=False):
    check(not any("outcome=Unsupported" in x for x in lines), "unsupported call")
    records = iter(line for line in lines if line.startswith("T0 "))

    def take():
        return next(records, None)

    check(take() == "T0 BOOT 14", "boot")
    check(
        not expected["timed_out"] and expected["file_effects"] == [],
        "unhandled reference",
    )
    check(
        (expected["signal"] is None) != (expected["exit"] is None),
        "ambiguous termination",
    )
    check([r["pid"] for r in diag(lines, "LAUNCH")] == ["1", "2"], "task publication")
    for path in ("/bin/probe", "/usr/lib/libSystem.B.dylib"):
        check(len({images(lines, n)[0][path] for n in (1, 2)}) == 2, "layout reuse")
    for n in (1, 2):
        check(take() == f"T0 START {n}", "start")
        want = (
            [dict(launch=str(n), len=str(len(stdin)), bytes="x" + stdin.hex())]
            if stdin or observed
            else []
        )
        check(diag(lines, "STDIN", n) == want, "stdin delivery")
        streams = {"1": bytearray(), "2": bytearray()}
        line = take()
        while line and line.startswith("T0 DATA "):
            parts = line.split()
            check(
                len(parts) == 5 and parts[2] == str(n) and parts[3] in streams,
                "data record",
            )
            streams[parts[3]].extend(bytes.fromhex(parts[4]))
            line = take()
        for fd, key in (("1", "stdout_hex"), ("2", "stderr_hex")):
            check(streams[fd] == bytes.fromhex(expected[key]), key)
        if expected["signal"] is None:
            check(
                line == f"T0 EXIT {n} {expected['exit']}"
                and not diag(lines, "SIGNAL", n),
                "exit",
            )
        else:
            events = diag(lines, "SIGNAL", n)
            check(
                line == f"T0 SIGNAL {n} {expected['signal']}"
                and len(events) == 1
                and events[0]["signal"] == str(expected["signal"])
                and events[0]["pid"] == str(n),
                "signal",
            )
        check(
            not diag(lines, "UNSUPPORTED", n) and not diag(lines, "FAULT", n),
            "unsupported or fault",
        )
        check(diag(lines, "FILES", n) == [dict(launch=str(n), open="0")], "file leak")
        end = diag(lines, "END", n)
        check(
            len(end) == 1
            and end[0]["pid"] == str(n)
            and int(end[0]["released"]) > 0
            and all(end[0][k] == "0" for k in ("frames", "tables", "left")),
            "teardown",
        )
    for n, reason, detail in (
        (3, "MISSING_DYLIB", "MissingDylib"),
        (4, "IMAGE_OVERLAP", "ImageOverlap"),
    ):
        refused = [s for s in lines if s.startswith(f"TIROL DIAG REFUSED launch={n} ")]
        check(
            len(refused) == 1 and detail in refused[0] and not diag(lines, "SVC", n),
            "refusal",
        )
        check(
            take() == f"T0 START {n}" and take() == f"T0 FAULT {n} {reason}",
            "loader control",
        )
    check(list(records) == ["T0 CLEAN 0 0", "T0 END"], "final teardown")


def inputs(case):
    check(not case["env"], "environment unsupported")
    fixtures = case["fixtures"]
    check(
        len(fixtures) == int(case["id"] == "normal-open-fixture"), "unexpected fixture"
    )
    check(not fixtures or fixtures[0]["path"] == "data.bin", "unexpected file")
    payload = bytes.fromhex(fixtures[0]["hex"]) if fixtures else None
    argv = ", ".join(json.dumps(v, ensure_ascii=False) for v in case["argv"])
    return "let args = [" + argv + "];", payload


def entry(lines, case, diag, images):
    for n in (1, 2):
        (expected,) = diag(lines, "EXPECT", n)
        (actual,) = diag(lines, "MAIN", n)
        check(actual["argc"] == str(len(case["argv"])), "argc")
        check(actual["target"] == expected["target"], "entry target")
        segments = images(lines, n)[1]
        for field, path in (("target", "/bin/probe"), ("site", "/usr/lib/dyld")):
            check(
                any(
                    p == path and lo <= int(actual[field]) < hi and perm == 5
                    for p, lo, hi, perm in segments
                ),
                "executable entry",
            )
        apple = [
            "executable_path=/bin/probe",
            f"tirol_store={int(expected['store']):#x}",
        ]
        want = [
            dict(
                launch=str(n),
                reg=str(reg),
                index=str(i),
                bytes="x" + arg.encode().hex(),
            )
            for reg, args in ((1, case["argv"]), (3, apple))
            for i, arg in enumerate(args)
        ]
        check(diag(lines, "ARG", n) == want, "entry strings")


def signing(lines, diag, images, observed):
    """Require real permission faults and signing state on the shared queue."""
    expected = []
    for n in (1, 2):
        pages = [
            va
            for path, lo, hi, perm in images(lines, n)[1]
            if path == "/bin/probe" and perm == 5
            for va in range(lo, hi, 16384)
        ]
        check(bool(pages), "text")
        expected.append(f"T0 START {n}")
        expected.extend(f"LIFE NX {n} {va:#x}" for va in pages)
        if n == 2:
            expected.append("LIFE STALE 2 1 1")
        expected.append(f"LIFE ACTIVE {n} {n} {n} 22020201")
        if observed:
            expected.append(f"MAIN {n}")
        seen = set()
        for fault in diag(lines, "FETCH", n):
            esr = int(fault["esr"], 16)
            va = int(fault["far"], 16) & ~16383
            check(
                esr >> 26 == 0x20 and esr & 63 == 15 and fault["far"] == fault["elr"],
                "fetch",
            )
            check(va in pages and va not in seen, "page")
            seen.add(va)
            expected.extend(
                [f"FETCH {n}", f"LIFE CHECK {n} {va:#x}", f"LIFE RX {n} {va:#x}"]
            )
        check(bool(seen), "execution")
        expected.extend([f"STOP {n}", f"LIFE CLEARED {n} {n} {n}"])
    actual = []
    for line in lines:
        if line.startswith("LIFE ") or line in ("T0 START 1", "T0 START 2"):
            actual.append(line)
        elif line.startswith(("TIROL DIAG FETCH ", "TIROL DIAG MAIN ")):
            actual.append(line.split()[2] + " " + line.split()[3].split("=")[1])
        elif line.startswith(("T0 EXIT ", "T0 SIGNAL ")):
            actual.append("STOP " + line.split()[2])
    check(actual == expected, "signing lifecycle")
