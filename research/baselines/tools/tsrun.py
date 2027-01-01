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
    buf, reason, t_buf = b"", "exit", 0.0
    QUIET = 0.5  # an unterminated line counts as a prompt only after this much silence
    with open(a.out, "w") as out:
        def emit(raw, t=None):
            line = f"{(t if t is not None else time.monotonic())-t0:.3f} " + raw.decode("utf-8", "replace").rstrip("\r\n")
            out.write(line + "\n"); out.flush(); print(line, flush=True)
        while True:
            left = a.timeout - (time.monotonic() - t0)
            if left <= 0:
                reason = "timeout"; break
            r, _, _ = select.select([p.stdout], [], [], min(left, QUIET))
            if not r:
                if buf and time.monotonic() - t_buf >= QUIET and any(s.search(buf) for s in stop):
                    emit(buf, t_buf); buf = b""; reason = "stop"; break  # e.g. "login: " with no newline
                if p.poll() is not None: break
                continue
            chunk = os.read(p.stdout.fileno(), 65536)
            if not chunk: break
            buf += chunk; t_buf = time.monotonic()
            *lines, buf = buf.split(b"\n")
            hit = False
            for l in lines:
                emit(l)
                if any(s.search(l) for s in stop): hit = True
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
