#!/usr/bin/env python3
"""Run one baseline stage script in a disposable Modal sandbox and stream its output to a local log.

Usage: run_stage.py <stage.sh> <log> [--cpu N] [--mem MiB] [--timeout S] [--env K=V ...]

The sandbox is created for this run and terminated at the end (including on error). The stage
script and ../tools are copied into /work/a10 inside the sandbox. Nothing is mounted from the host.
Credentials come from MODAL_TOKEN_ID / MODAL_TOKEN_SECRET in the environment and are never logged.
"""
import argparse, pathlib, sys, time
import modal

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("stage"); ap.add_argument("log")
    ap.add_argument("--cpu", type=float, default=8); ap.add_argument("--mem", type=int, default=32768)
    ap.add_argument("--timeout", type=int, default=6 * 3600)
    ap.add_argument("--env", action="append", default=[])
    ap.add_argument("--base", choices=["debian-slim", "ubuntu24.04"], default="debian-slim")
    a = ap.parse_args()
    if a.base == "ubuntu24.04":
        base = modal.Image.from_registry("ubuntu:24.04", add_python="3.12")
    else:
        base = modal.Image.debian_slim(python_version="3.12")
    image = (base.apt_install("ca-certificates", "curl", "xz-utils", "git", "procps", "time", "file")
             .add_local_dir(str(ROOT / "inputs"), "/work/a10/inputs")
             .add_local_dir(str(ROOT / "tools"), "/work/a10/tools")
             .add_local_dir(str(ROOT / "profiles"), "/work/a10/profiles")
             .add_local_file(str(pathlib.Path(a.stage).resolve()), "/work/a10/stage.sh"))
    app = modal.App.lookup("tirol", create_if_missing=True)
    env = dict(kv.split("=", 1) for kv in a.env)
    t0 = time.time()
    sb = modal.Sandbox.create(image=image, app=app, cpu=a.cpu, memory=a.mem, timeout=a.timeout)
    try:
        with open(a.log, "w") as log:
            log.write(f"# sandbox {sb.object_id} base={a.base} cpu={a.cpu} mem={a.mem} created_in={time.time()-t0:.1f}s\n"); log.flush()
            p = sb.exec("bash", "-c", "cd /work/a10 && exec bash stage.sh 2>&1", env=env or None, timeout=a.timeout)
            for line in p.stdout:
                log.write(line); log.flush()
            p.wait()
            log.write(f"# stage exit {p.returncode} wall={time.time()-t0:.1f}s\n")
        return p.returncode
    finally:
        sb.terminate()

if __name__ == "__main__":
    sys.exit(main())
