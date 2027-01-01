#!/usr/bin/env python3
"""Run one D02 stage script in a disposable Modal sandbox; stream its output to a local log.

Usage: run_stage.py <stage.sh> <bundle.tar> <log> [--cpu N] [--mem MiB] [--timeout S] [--pull REMOTE:LOCAL]

<bundle.tar> (made by modal/bundle.sh) is unpacked at /work/repo. The sandbox is terminated at the end,
also on error. --pull copies a file out of the sandbox before it ends. Credentials come from
MODAL_TOKEN_ID / MODAL_TOKEN_SECRET in the environment and are never logged.
"""
import argparse, pathlib, sys, time
import modal


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("stage"); ap.add_argument("bundle"); ap.add_argument("log")
    ap.add_argument("--cpu", type=float, default=8); ap.add_argument("--mem", type=int, default=16384)
    ap.add_argument("--timeout", type=int, default=2 * 3600)
    ap.add_argument("--pull", action="append", default=[])
    a = ap.parse_args()
    image = (modal.Image.from_registry("ubuntu:24.04", add_python="3.12")
             .apt_install("ca-certificates", "curl", "xz-utils", "git", "procps", "file", "bc")
             .add_local_file(str(pathlib.Path(a.bundle).resolve()), "/work/bundle.tar")
             .add_local_file(str(pathlib.Path(a.stage).resolve()), "/work/stage.sh"))
    app = modal.App.lookup("tirol", create_if_missing=True)
    t0 = time.time()
    sb = modal.Sandbox.create(image=image, app=app, cpu=a.cpu, memory=a.mem, timeout=a.timeout)
    try:
        with open(a.log, "w") as log:
            log.write(f"# sandbox {sb.object_id} cpu={a.cpu} mem={a.mem} created_in={time.time()-t0:.1f}s\n"); log.flush()
            p = sb.exec("bash", "-c", "mkdir -p /work/repo && tar -xf /work/bundle.tar -C /work/repo && cd /work && exec bash stage.sh 2>&1",
                        timeout=a.timeout)
            for line in p.stdout:
                log.write(line); log.flush()
            p.wait()
            log.write(f"# stage exit {p.returncode} wall={time.time()-t0:.1f}s\n")
        for spec in a.pull:
            remote, local = spec.split(":", 1)
            with sb.open(remote, "rb") as f, open(local, "wb") as out:
                out.write(f.read())
        return p.returncode
    finally:
        sb.terminate()


if __name__ == "__main__":
    sys.exit(main())
