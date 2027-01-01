#!/usr/bin/env python3
"""Run a command, timestamp every output line, stop at a terminal marker or a timeout.

Usage: tsrun.py --profile PROFILE.json --out LOG [--timeout S] -- CMD...

Each output line is written as "<seconds since spawn, 3 decimals> <raw line>". Output is read as
bytes and decoded with errors=replace, so arbitrary guest bytes never crash the capture. When a line
matches a profile's "stop" pattern (or the timeout expires) the child process group gets SIGTERM,
then SIGKILL after 5 s. The final line records "# tsrun end reason=<stop|timeout|exit> rc=<n>".
The guest's own exit status is never inferred from the emulator's exit code.
"""
import argparse, json, os, re, select, signal, subprocess, sys, time

def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--profile", required=True); ap.add_argument("--out", required=True)
    ap.add_argument("--timeout", type=float, default=900); ap.add_argument("cmd", nargs="+")
    a = ap.parse_args(argv)
    prof = json.load(open(a.profile))
    stop = [re.compile(p.encode()) for p in prof.get("stop", [])]
    t0 = time.monotonic()
    p = subprocess.Popen(a.cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                         start_new_session=True)
    buf, reason = b"", "exit"
    with open(a.out, "w") as out:
        def emit(raw):
            line = f"{time.monotonic()-t0:.3f} " + raw.decode("utf-8", "replace").rstrip("\r\n")
            out.write(line + "\n"); out.flush(); print(line, flush=True)
        while True:
            left = a.timeout - (time.monotonic() - t0)
            if left <= 0:
                reason = "timeout"; break
            r, _, _ = select.select([p.stdout], [], [], min(left, 1.0))
            if not r:
                if p.poll() is not None: break
                continue
            chunk = os.read(p.stdout.fileno(), 65536)
            if not chunk: break
            buf += chunk
            *lines, buf = buf.split(b"\n")
            hit = False
            for l in lines:
                emit(l)
                if any(s.search(l) for s in stop): hit = True
            if not hit and buf and any(s.search(buf) for s in stop):
                emit(buf); buf = b""; hit = True  # unterminated prompt, e.g. "login: "
            if hit:
                reason = "stop"; break
        if buf: emit(buf)
        if p.poll() is None:
            os.killpg(p.pid, signal.SIGTERM)
            try: p.wait(5)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL); p.wait()
        out.write(f"# tsrun end reason={reason} rc={p.returncode} wall={time.monotonic()-t0:.3f}\n")
    return 0

if __name__ == "__main__":
    sys.exit(main())
