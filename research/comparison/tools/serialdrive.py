#!/usr/bin/env python3
"""Drive a guest shell on a serial console: boot, wait for a prompt, run a command script.

  python3 serialdrive.py --script CMDS.json --out LOG [--boot-timeout S] -- RUNNER ARGS...

CMDS.json is a list of {"id": ..., "sh": "...", "timeout_s": N}. Each command is sent as
  echo @D02B <id>@; <sh>; echo @D02E <id> $?@
and its output is what lies between the two markers. Every output line is logged with its time
since spawn. A shell is proven, not guessed: after `--min-boot` seconds, once serial output has
been quiet for `--quiet` seconds, the driver sends `echo @D02P$((6*7))@` and accepts the prompt only
when `@D02P42@` comes back (the shell evaluated it; a console that merely echoes input cannot).
It probes again after each later quiet period, at most every `--probe-every` seconds.
The result JSON (last line of LOG, prefixed '# result ') lists each command's output, exit status
and wall time, or `timeout`. The guest's statuses are parsed from its own echo, never from QEMU's.
"""
import argparse, json, os, re, select, signal, subprocess, sys, time

ANSI = re.compile(rb"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b[()][A-Za-z0-9]|\r|\x00")
PROBE, PROOF = b"echo @D02P$((6*7))@\n", b"@D02P42@"


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--script", required=True); ap.add_argument("--out", required=True)
    ap.add_argument("--boot-timeout", type=float, default=1500); ap.add_argument("--quiet", type=float, default=8)
    ap.add_argument("--min-boot", type=float, default=30); ap.add_argument("--probe-every", type=float, default=30)
    ap.add_argument("--probe-wait", type=float, default=15); ap.add_argument("cmd", nargs="+")
    a = ap.parse_args(argv)
    script = json.load(open(a.script))
    t0 = time.monotonic()
    p = subprocess.Popen(a.cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         start_new_session=True)
    log = open(a.out, "w")
    buf = bytearray()
    last = [t0]

    def pump(wait):
        r, _, _ = select.select([p.stdout], [], [], wait)
        if r:
            chunk = os.read(p.stdout.fileno(), 65536)
            if not chunk:
                return False
            buf.extend(chunk)
            last[0] = time.monotonic()
            for line in chunk.decode("utf-8", "replace").splitlines():
                log.write(f"{time.monotonic()-t0:.3f} {line}\n")
            log.flush()
        return True

    result = {"boot": None, "commands": []}
    # 1. boot until a probe proves a shell
    probes, probed_at, probe_pos = [], None, 0
    while True:
        now = time.monotonic()
        if now - t0 > a.boot_timeout:
            result["boot"] = {"status": "timeout", "s": round(now - t0, 3), "probes": probes}
            break
        if not pump(0.5):
            result["boot"] = {"status": "runner-exited", "s": round(now - t0, 3), "probes": probes}
            break
        if probed_at is not None and PROOF in ANSI.sub(b"", bytes(buf[probe_pos:])):
            result["boot"] = {"status": "prompt", "s": round(probed_at - t0, 3),
                              "proven_s": round(time.monotonic() - t0, 3), "probes": probes}
            break
        if probed_at is not None and now - probed_at < max(a.probe_wait, a.probe_every):
            continue
        if now - t0 > a.min_boot and now - last[0] > a.quiet:
            probed_at, probe_pos = now, len(buf)
            probes.append(round(now - t0, 3))
            log.write(f"{now-t0:.3f} # probe\n"); log.flush()
            p.stdin.write(PROBE); p.stdin.flush()
    # 2. commands
    if result["boot"]["status"] == "prompt":
        for c in script:
            buf.clear()
            s = time.monotonic()
            line = f"echo @D02B {c['id']}@; {c['sh']}; echo @D02E {c['id']} $?@\n"
            p.stdin.write(line.encode()); p.stdin.flush()
            end = re.compile(rb"@D02E " + re.escape(c["id"].encode()) + rb" (\d+)@")
            status, rc = "timeout", None
            while time.monotonic() - s < c.get("timeout_s", 60):
                if not pump(0.5):
                    status = "runner-exited"; break
                clean = ANSI.sub(b"", bytes(buf))
                m = end.search(clean)
                if m:
                    status, rc = "done", int(m.group(1)); break
            clean = ANSI.sub(b"", bytes(buf)).decode("utf-8", "replace")
            begin = clean.find(f"@D02B {c['id']}@\n")
            out = clean[begin + len(f"@D02B {c['id']}@\n"):] if begin >= 0 else clean
            out = out.split(f"@D02E {c['id']}")[0]
            result["commands"].append({"id": c["id"], "status": status, "rc": rc,
                                       "wall_s": round(time.monotonic() - s, 3), "output": out[-4000:]})
            if status != "done":
                break
    if p.poll() is None:
        os.killpg(p.pid, signal.SIGTERM)
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, signal.SIGKILL); p.wait()
    import resource
    result["child_maxrss_kib"] = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss  # Linux: KiB
    log.write("# result " + json.dumps(result) + "\n")
    log.close()
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
