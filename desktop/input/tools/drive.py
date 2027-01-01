#!/usr/bin/env python3
"""Run the X04 guest under QEMU and replay one input vector into it over QMP. Original (Apache-2.0).

Used as the command of `python3 -m qa.runner.t0 run ... -- python3 drive.py ... {challenge}`:
QEMU's serial goes to stdout unchanged, so the T0 runner grades the guest's own records.

One run = one virtio keyboard (always: F24 ends the run) plus at most one pointer device
(mouse, tablet or multitouch). QMP `input-send-event` is sent without `device`, so QEMU routes
each event to the one device that accepts its kind: keys to the keyboard, rel/abs/mtt to the
pointer. (QEMU 10/11 refuse `device` for heads not bound to a console; one pointer per run
keeps the routing unambiguous.) Button events are only meaningful with a pointer device.

Vector format (one command per line, `#` comments):
  layout us|de|jp            keyboard layout the guest compiles in (first line; default us)
  device mouse|tablet|touch  the pointer device of the run (default none)
  tap K [K ...]              press K1..Kn in order, release in reverse (a chord)
  down K / up K              one key edge; K is an xkb key name from keytable.py (AC01, LFSH)
  rel DX DY                  relative motion (mouse)
  abs X Y                    absolute position, 0..32767 (tablet)
  wheel N                    N wheel notches; positive is up. (QEMU's virtio mouse sends
                             nothing for wheel-left/right, so there is no hwheel.)
  btn left|right|middle down|up
  click left|right|middle
  touch SLOT ID X Y          finger down (multitouch); X, Y in 0..32767
  move SLOT X Y              finger motion
  lift SLOT                  finger up
  frame                      (touch) send the moves queued since the last frame together
  wait MS
The driver appends `down FK24` (the end marker) itself.
"""
import argparse
import ctypes
import json
import os
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import keytable  # noqa: E402

LAYOUT_IDS = {"us": 1, "de": 2, "jp": 3}
DEVICES = {
    "mouse": "virtio-mouse-device",
    "tablet": "virtio-tablet-device",
    "touch": "virtio-multitouch-device",
}
BUTTONS = {"left", "right", "middle"}
PACE = float(os.environ.get("X04_PACE_MS", "15")) / 1000


def qcodes():
    out = {}
    for ev, _hid, _mac, xkb, qcode, _cls, _fixed in keytable.KEYS:
        out[xkb] = (ev, qcode)
    out["FK24"] = (keytable.END_MARKER[0], keytable.END_MARKER[1])
    return out


def key_event(name, down, table):
    if name.startswith("EV") and name[2:].isdigit():
        # Raw evdev code for keys outside the table (negative controls): QEMU maps the qcode.
        raise SystemExit(f"raw evdev key {name}: use a qcode name with the q: prefix")
    if name.startswith("q:"):
        qcode = name[2:]
    else:
        if name not in table:
            raise SystemExit(f"unknown key {name}")
        qcode = table[name][1]
        if qcode is None:
            raise SystemExit(f"key {name} has no QEMU qcode")
    return {"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": qcode}}}


def parse(text):
    """Vector text -> (layout, device, frames); a frame is a list of QMP InputEvents or a wait."""
    table = qcodes()
    layout, device, frames, pending, ids = "us", None, [], [], {}
    for n, raw in enumerate(text.splitlines(), 1):
        line = raw.split("#", 1)[0].split()
        if not line:
            continue
        op, args = line[0], line[1:]
        try:
            if op == "layout":
                layout = args[0]
                assert layout in LAYOUT_IDS
            elif op == "device":
                device = args[0]
                assert device in DEVICES
            elif op == "tap":
                for k in args:
                    frames.append([key_event(k, True, table)])
                for k in reversed(args):
                    frames.append([key_event(k, False, table)])
            elif op in ("down", "up"):
                frames.append([key_event(args[0], op == "down", table)])
            elif op == "rel":
                frames.append([{"type": "rel", "data": {"axis": "x", "value": int(args[0])}},
                               {"type": "rel", "data": {"axis": "y", "value": int(args[1])}}])
            elif op == "abs":
                frames.append([{"type": "abs", "data": {"axis": "x", "value": int(args[0])}},
                               {"type": "abs", "data": {"axis": "y", "value": int(args[1])}}])
            elif op == "wheel":
                v = int(args[0])
                b = "wheel-up" if v > 0 else "wheel-down"
                for _ in range(abs(v)):
                    frames.append([{"type": "btn", "data": {"down": True, "button": b}}])
                    frames.append([{"type": "btn", "data": {"down": False, "button": b}}])
            elif op in ("btn", "click"):
                assert args[0] in BUTTONS
                edges = [args[1] == "down"] if op == "btn" else [True, False]
                for d in edges:
                    frames.append([{"type": "btn", "data": {"down": d, "button": args[0]}}])
            elif op == "touch":
                slot, tid, x, y = map(int, args)
                ids[slot] = tid
                frames.append([
                    {"type": "mtt", "data": {"type": "begin", "slot": slot, "tracking-id": tid,
                                             "axis": "x", "value": x}},
                    {"type": "mtt", "data": {"type": "data", "slot": slot, "tracking-id": tid,
                                             "axis": "x", "value": x}},
                    {"type": "mtt", "data": {"type": "data", "slot": slot, "tracking-id": tid,
                                             "axis": "y", "value": y}},
                ])
            elif op == "move":
                slot, x, y = map(int, args)
                tid = ids[slot]  # QEMU sends ABS_MT_SLOT only with begin/update, not data
                pending += [
                    {"type": "mtt", "data": {"type": "update", "slot": slot, "tracking-id": tid,
                                             "axis": "x", "value": x}},
                    {"type": "mtt", "data": {"type": "data", "slot": slot, "tracking-id": tid,
                                             "axis": "x", "value": x}},
                    {"type": "mtt", "data": {"type": "data", "slot": slot, "tracking-id": tid,
                                             "axis": "y", "value": y}},
                ]
            elif op == "frame":
                frames.append(pending)
                pending = []
            elif op == "lift":
                frames.append([{"type": "mtt", "data": {"type": "end", "slot": int(args[0]),
                                                        "tracking-id": -1, "axis": "x",
                                                        "value": 0}}])
            elif op == "wait":
                frames.append(int(args[0]) / 1000)
            else:
                raise SystemExit(f"line {n}: unknown command {op}")
        except (IndexError, ValueError, AssertionError) as e:
            raise SystemExit(f"line {n}: bad arguments: {raw!r} ({e})")
    if pending:
        frames.append(pending)
    # The guest powers off on the F24 press, so no release follows it.
    frames.append([key_event("FK24", True, table)])
    return layout, device, frames


class Qmp:
    def __init__(self, path, deadline=10):
        end = time.monotonic() + deadline
        while True:
            try:
                self.sock = socket.socket(socket.AF_UNIX)
                self.sock.connect(path)
                break
            except OSError:
                if time.monotonic() > end:
                    raise
                time.sleep(0.05)
        self.file = self.sock.makefile("rwb")
        self.read()  # greeting
        self.call("qmp_capabilities")

    def read(self):
        while True:
            line = self.file.readline()
            if not line:
                raise EOFError("QMP closed")
            msg = json.loads(line)
            if "event" not in msg:
                return msg

    def call(self, cmd, **args):
        self.file.write(json.dumps({"execute": cmd, "arguments": args}).encode() + b"\n")
        self.file.flush()
        reply = self.read()
        if "error" in reply:
            raise RuntimeError(f"QMP {cmd}: {reply['error']}")
        return reply["return"]


def die_with_parent():
    # Linux: QEMU gets SIGKILL when this driver dies (the T0 runner kills it on timeout).
    libc = ctypes.CDLL(None, use_errno=True)
    libc.prctl(1, signal.SIGKILL)  # PR_SET_PDEATHSIG


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--elf", required=True)
    ap.add_argument("--vector", required=True)
    ap.add_argument("--qemu", default=os.environ.get("QEMU", "qemu-system-aarch64"))
    ap.add_argument("--log", help="write the QMP frames sent here (JSON lines)")
    ap.add_argument("challenge")
    a = ap.parse_args()
    layout, device, frames = parse(Path(a.vector).read_text())
    tmp = tempfile.mkdtemp(prefix="x04-")
    sock = os.path.join(tmp, "qmp")
    machine = os.environ.get("TIROL_MACHINE", "virt-8.2")
    cmd = [
        a.qemu, "-machine", machine + ",gic-version=3,virtualization=off,secure=off",
        "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", "512M",
        "-display", "none", "-monitor", "none", "-serial", "stdio", "-nodefaults",
        "-nic", "none", "-no-reboot", "-kernel", a.elf,
        "-global", "virtio-mmio.force-legacy=false",
        "-qmp", f"unix:{sock},server=on,wait=off",
        "-device", f"loader,file={a.challenge},addr=0x41000000,force-raw=on",
        "-device", f"loader,addr=0x41000010,data={LAYOUT_IDS[layout]},data-len=4",
        "-device", "virtio-keyboard-device",
    ]
    if device:
        cmd += ["-device", DEVICES[device]]
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL,
                            preexec_fn=die_with_parent)
    qmp = Qmp(sock)
    started = threading.Event()
    failed = []

    def inject():
        started.wait()
        log = open(a.log, "w") if a.log else None
        try:
            for f in frames:
                if isinstance(f, float):
                    time.sleep(f)
                    continue
                qmp.call("input-send-event", events=f)
                if log:
                    log.write(json.dumps(f) + "\n")
                time.sleep(PACE)
        except (OSError, EOFError, RuntimeError) as e:
            failed.append(str(e))
            print(f"drive.py: injection failed: {e}", file=sys.stderr, flush=True)
            proc.kill()  # the guest would wait for the end marker forever
        finally:
            if log:
                log.close()

    t = threading.Thread(target=inject, daemon=True)
    t.start()
    out = sys.stdout.buffer
    for line in proc.stdout:
        out.write(line)
        out.flush()
        if line.startswith(b"T0 START 1"):
            started.set()
        if line.startswith((b"T0 END", b"T0 PANIC")):
            break
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
    return 1 if failed else proc.returncode


if __name__ == "__main__":
    sys.exit(main())
