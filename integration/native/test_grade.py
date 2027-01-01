import json
import sys
from pathlib import Path

from grade import grade, entry, signing

sys.path.insert(0, str(Path("integration/dynamic/tools").resolve()))
from diag import diag, images

count = 0
for case in json.load(open("fixtures/native/cases.json"))["cases"]:
    ref = json.load(open("fixtures/native/expected/" + case["id"] + ".json"))["outcome"]
    stdin = bytes.fromhex(case["stdin_hex"])
    lines = ["T0 BOOT 14"]
    for n in (1, 2):
        lines.extend([f"TIROL DIAG LAUNCH pid={n}", f"T0 START {n}"])
        if stdin:
            lines.append(
                f"TIROL DIAG STDIN launch={n} len={len(stdin)} bytes=x{stdin.hex()}"
            )
        for path in ("/bin/probe", "/usr/lib/libSystem.B.dylib"):
            lines.append(f"TIROL DIAG IMAGE launch={n} path={path} base=0x{n}000")
        for fd, k in enumerate(("stdout_hex", "stderr_hex"), 1):
            for i in range(0, len(ref[k]), 1024):
                lines.append(f"T0 DATA {n} {fd} " + ref[k][i : i + 1024])
        if ref["signal"] is not None:
            lines.extend(
                [f"TIROL DIAG SIGNAL launch={n} pid={n} signal=6", f"T0 SIGNAL {n} 6"]
            )
        else:
            lines.append(f"T0 EXIT {n} " + str(ref["exit"]))
        lines.extend(
            [
                f"TIROL DIAG FILES launch={n} open=0",
                f"TIROL DIAG END launch={n} pid={n} frames=0 tables=0 left=0 released=1",
            ]
        )
    lines.extend(
        [
            "T0 START 3",
            "TIROL DIAG REFUSED launch=3 MissingDylib",
            "T0 FAULT 3 MISSING_DYLIB",
            "T0 START 4",
            "TIROL DIAG REFUSED launch=4 ImageOverlap",
            "T0 FAULT 4 IMAGE_OVERLAP",
            "T0 CLEAN 0 0",
            "T0 END",
        ]
    )
    grade(lines, ref, diag, images, stdin)
    if stdin:
        for n in (1, 2):
            for value in (b"", b"!" + stdin[1:]):
                altered = [
                    f"TIROL DIAG STDIN launch={n} len={len(value)} bytes=x{value.hex()}"
                    if l.startswith(f"TIROL DIAG STDIN launch={n} ")
                    else l
                    for l in lines
                ]
                try:
                    grade(altered, ref, diag, images, stdin)
                except ValueError as e:
                    assert str(e) == "stdin delivery"
                    count += 1
                else:
                    sys.exit("missed stdin mutation")
    for bad in (
        lines[:-1],
        [x.replace("open=0", "open=1") for x in lines],
        [x.replace("base=0x2000", "base=0x1000") for x in lines],
        [
            x.replace("T0 EXIT 1 ", "T0 SIGNAL 1 ").replace(
                "T0 SIGNAL 1 6", "T0 EXIT 1 134"
            )
            for x in lines
        ],
        [x.replace("T0 START 1", "T0 DATA 1 2 ff") for x in lines],
        [x.replace("ImageOverlap", "MissingDylib") for x in lines],
    ):
        try:
            grade(bad, ref, diag, images, stdin)
        except ValueError:
            count += 1
        else:
            sys.exit("missed negative")
print("20 synthetic transcripts passed,", count, "rejections")

# Synthetic register and address-space observations, independent of private inputs.
records = []
for n in (1, 2):
    prefix = "TIROL DIAG "
    records += [
        f"{prefix}EXPECT launch={n} target=4100 store=8192",
        f"{prefix}SEG launch={n} path=/bin/probe va=0x1000 len=0x100 perm=5",
        f"{prefix}SEG launch={n} path=/usr/lib/dyld va=0x3000 len=0x100 perm=5",
        f"{prefix}MAIN launch={n} target=4100 argc=2 site=12296",
    ]
    for reg, strings in [
        (1, ["probe", ""]),
        (3, ["executable_path=/bin/probe", "tirol_store=0x2000"]),
    ]:
        for i, value in enumerate(strings):
            records.append(
                f"{prefix}ARG launch={n} reg={reg} index={i} bytes=x{value.encode().hex()}"
            )
sample = {"argv": ["probe", ""]}
entry(records, sample, diag, images)
for old, new in [
    ("argc=2", "argc=1"),
    ("site=12296", "site=4100"),
    ("target=4100 argc", "target=4104 argc"),
    ("perm=5", "perm=3"),
    ("index=1 bytes=x", "index=1 bytes=xff"),
    ("reg=3", "reg=2"),
    ("MAIN launch", "SKIP launch"),
]:
    try:
        entry([x.replace(old, new) for x in records], sample, diag, images)
    except ValueError:
        continue
    sys.exit("accepted incorrect entry observation")
print("entry observation passed, 7 rejections")

# Synthetic only. Bind each fetched text page to one permission check and
# publication. An unfetched page may remain NX until the task exits.

events = []
for n in (1, 2):
    events.extend(
        [
            f"TIROL DIAG SEG launch={n} path=/bin/probe va=0x4000 len=0x8000 perm=5",
            f"T0 START {n}",
            f"LIFE NX {n} 0x4000",
            f"LIFE NX {n} 0x8000",
        ]
    )
    if n == 2:
        events.append("LIFE STALE 2 1 1")
    events.extend(
        [
            f"LIFE ACTIVE {n} {n} {n} 22020201",
            f"TIROL DIAG MAIN launch={n} target=16388",
            f"TIROL DIAG FETCH launch={n} esr=0x8200000f far=0x4004 elr=0x4004",
            f"LIFE CHECK {n} 0x4000",
            f"LIFE RX {n} 0x4000",
            f"T0 EXIT {n} 37",
            f"LIFE CLEARED {n} {n} {n}",
        ]
    )
signing(events, diag, images, True)
signing([x for x in events if "DIAG MAIN" not in x], diag, images, False)
bad_events = [events[:i] + events[i + 1 :] for i in range(len(events))]
for old, new in [
    ("esr=0x8200000f", "esr=0x82000004"),
    ("far=0x4004", "far=0x8004"),
    ("0x4004", "0xc004"),
    ("22020201", "22000201"),
    ("CHECK 1", "RX 1"),
    ("ACTIVE 2 2 2", "ACTIVE 2 2 1"),
    ("CLEARED 1 1 1", "CLEARED 1 1 2"),
]:
    bad_events.append([x.replace(old, new) for x in events])
bad_events.append(events + ["LIFE ACTIVE 3 3 3 22020201"])
for bad in bad_events:
    try:
        signing(bad, diag, images, True)
    except ValueError:
        continue
    sys.exit("accepted invalid signing lifecycle")
print(f"shared signing passed, {len(bad_events)} rejections")
