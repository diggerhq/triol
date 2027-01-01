#!/usr/bin/env python3
"""Time emulator startup alone: spawn CMD with extra args '-S -qmp unix:SOCK,server=on,wait=off', i.e. the
full machine (firmware flash, disk, devices) built but no guest instruction run, and report seconds from spawn
to the QMP greeting. Then quit the emulator over QMP.

Usage: emu_startup.py [--timeout S] -- CMD...   (prints one JSON line)
"""
import argparse, json, os, socket, subprocess, sys, tempfile, time

def main(argv=None):
    ap = argparse.ArgumentParser(); ap.add_argument("--timeout", type=float, default=60); ap.add_argument("cmd", nargs="+")
    a = ap.parse_args(argv)
    d = tempfile.mkdtemp(); sock = os.path.join(d, "qmp")
    t0 = time.monotonic()
    p = subprocess.Popen(a.cmd + ["-S", "-qmp", f"unix:{sock},server=on,wait=off"], stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, start_new_session=True)
    res = {"v": 0, "status": "fail"}
    while time.monotonic() - t0 < a.timeout and p.poll() is None:
        try:
            s = socket.socket(socket.AF_UNIX); s.connect(sock)
            fh = s.makefile("rwb"); greet = fh.readline(); t = time.monotonic() - t0
            if b"QMP" in greet:
                res.update(status="ok", emulator_startup_s=round(t, 3))
                for cmd in (b'{"execute":"qmp_capabilities"}\n', b'{"execute":"quit"}\n'):
                    fh.write(cmd); fh.flush(); fh.readline()
            s.close(); break
        except OSError:
            time.sleep(0.005)
    try: p.wait(10)
    except subprocess.TimeoutExpired: p.kill(); p.wait()
    if res["status"] != "ok": res["stderr"] = p.stderr.read().decode("utf-8", "replace")[-500:]
    res["rc"] = p.returncode
    print(json.dumps(res)); return 0 if res["status"] == "ok" else 1

if __name__ == "__main__":
    sys.exit(main())
