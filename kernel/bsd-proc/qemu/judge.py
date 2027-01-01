"""Require the exact trap trace. An arbitrary timeout never passes the control."""
import sys
from pathlib import Path

import t0


def trace(text):
    return "T0 DATA 1 2 " + text.encode("ascii").hex()


prefix = ["T0 BOOT 14", "T0 START 1"] + list(map(trace, [
    "pid=2 svc=42 x0=3 C=0",
    "pid=2 svc=244 x0=0 C=0",
    "pid=2 svc=7 x0=18446744073709551615 C=0",
    "Block { pid: 2, nr: 7, why: Wait(-1) }",
    "pid=3 svc=4 x0=16 C=0",
    "pid=3 svc=1 exit=3",
    "End { pid: 3, status: 768 }",
]))
success = prefix + [
    trace("Wake { pid: 2, why: Wait(-1) }"),
    trace("pid=2 svc=7 x0=3 C=0"),
    trace("pid=2 svc=3 x0=16 C=0"),
    "T0 DATA 1 1 CHALLENGE",
    trace("pid=2 svc=37 x0=3 C=1"),
    trace("pid=2 svc=7 x0=10 C=1"),
    trace("pid=2 svc=1 exit=0"),
    "T0 EXIT 1 0",
    "T0 END",
]
stalled = prefix + [trace("F03 deadlock")]

elf, directory, case = sys.argv[1:]
control = case == "wait4-dropped-wake"
command, profile = t0.qemu_command(elf, 0x44000000)
profile["case"] = case
record = t0.run(command, Path(directory) / (case + ".json"),
                expected=stalled + ["T0 END"] if control else success,
                profile=profile, timeout=5 if control else 15)
serial = b"".join(bytes.fromhex(chunk) for source, _, chunk in record["events"]
                  if source == "serial")
print(serial.decode("ascii", errors="replace"), end="")
print(case, record["verdict"])
if control:
    ok = (record["stop"] == "timeout" and record["verdict"]["reason"] == "timeout"
          and serial == ("\n".join(stalled) + "\n").encode())
else:
    ok = record["verdict"]["status"] == "pass"
if not ok:
    raise SystemExit(f"{case}: unexpected result")
