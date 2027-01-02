#!/usr/bin/env python3
"""Test configuration only: stands in for qemu-system-aarch64 in test_readback.py.

Reads a script from $FAKE_QEMU_SCRIPT (JSON list) and serves QMP on the -qmp unix socket.
Steps: {"say": line} prints a serial line; {"show": ppm-path} sets what `screendump` writes;
{"ack": true} blocks until one byte arrives on stdin; {"exit": n} exits.
"""
import json
import os
import shutil
import socket
import sys
import threading

args = sys.argv[1:]
qmp = args[args.index("-qmp") + 1].split(",")[0][len("unix:"):]
script = json.load(open(os.environ["FAKE_QEMU_SCRIPT"]))
shown = [None]

srv = socket.socket(socket.AF_UNIX)
srv.bind(qmp)
srv.listen(1)


def serve():
    c, _ = srv.accept()
    f = c.makefile("rwb")
    f.write(b'{"QMP": {"version": {}, "capabilities": []}}\n')
    f.flush()
    for line in f:
        m = json.loads(line)
        if m["execute"] == "screendump":
            shutil.copy(shown[0], m["arguments"]["filename"])
        f.write(b'{"return": {}}\n')
        f.flush()
        if m["execute"] == "quit":
            os._exit(0)


threading.Thread(target=serve, daemon=True).start()
for step in script:
    if "say" in step:
        sys.stdout.write(step["say"] + "\n")
        sys.stdout.flush()
    elif "show" in step:
        shown[0] = step["show"]
    elif "ack" in step:
        if not sys.stdin.buffer.read(1):
            sys.exit(3)
    elif "exit" in step:
        sys.exit(step["exit"])
threading.Event().wait(60)
