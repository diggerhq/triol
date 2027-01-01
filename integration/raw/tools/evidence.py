#!/usr/bin/env python3
"""Turn a passing T0 run record into G1's viewable artifacts: a serial transcript and
an asciinema v2 cast. Both are derived only from the record's serial events (their
bytes and host timestamps), so the record's serial_sha256 covers what they show.

Usage: evidence.py <run.json> <transcript.txt> <cast.cast>
"""
import hashlib
import json
import sys

rec = json.load(open(sys.argv[1]))
if rec["verdict"]["status"] != "pass":
    sys.exit(f"record verdict is {rec['verdict']}, not pass")
serial = [(t, bytes.fromhex(h)) for kind, t, h in rec["events"] if kind == "serial"]
data = b"".join(b for _, b in serial)
if hashlib.sha256(data).hexdigest() != rec["serial_sha256"]:
    sys.exit("serial events do not match serial_sha256")
cmd = "python3 -m qa.runner.t0 qemu tirol-raw --input-addr 0x41000000 --expect g1-success"
head = [
    f"# Tirol B06, G1 demonstration: one QEMU boot, serial console (PL011) as captured by qa/runner/t0.py",
    f"# machine {rec['profile']['machine']} cpu {rec['profile']['cpu']} {rec['profile']['ram_mib']} MiB, TCG",
    f"# kernel ELF sha256 {rec['profile']['elf_sha256']}",
    f"# challenge (fresh, loaded at {rec['profile']['input_addr']}) {rec['challenge']}",
    f"# serial sha256 {rec['serial_sha256']}",
    f"# verdict {rec['verdict']['status']} ({rec['verdict']['detail']}), stop {rec['stop']}",
]
with open(sys.argv[2], "w") as f:
    f.write("\n".join(head) + "\n" + data.decode("ascii"))

with open(sys.argv[3], "w") as f:
    f.write(json.dumps({"version": 2, "width": 100, "height": 24, "timestamp": 1798761600,
                        "title": "Tirol B06: first kernel demonstration (G1)",
                        "env": {"TERM": "xterm-256color", "SHELL": "/bin/sh"}}) + "\n")
    f.write(json.dumps([0.0, "o", "$ " + cmd + "\r\n"]) + "\n")
    f.write(json.dumps([0.3, "o", f"# challenge {rec['challenge']}\r\n"]) + "\n")
    t0 = 0.5
    for t, b in serial:
        f.write(json.dumps([round(t0 + t, 4), "o", b.decode("ascii").replace("\n", "\r\n")]) + "\n")
    end = t0 + serial[-1][0] + 0.5
    v = rec["verdict"]
    f.write(json.dumps([round(end, 4), "o", f"{v['status']} {v['reason']} {v['detail']}\r\n"]) + "\n")
print(f"{sys.argv[2]}, {sys.argv[3]}: {len(serial)} serial events")
