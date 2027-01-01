#!/usr/bin/env python3
"""P02: disposable guest job executor (local, offline).

One job = stage a flat workspace into a fresh read-only input volume, attach the shared
read-only base volume and a fresh per-job scratch volume with a random nonce, boot a new
QEMU guest with no network and no host directory, wait under limits, read logs and approved
artifacts back from the scratch image, classify, and delete everything the job touched.

Success is the only verdict that needs every check to pass. The verdict comes from the
scratch image as parsed on the host by the accepted F09 tool (drivers/virtio/tools/twv.py);
guest serial lines are only cross-checked. Anything unexpected lands in a failure verdict:

  success           terminator END status 0, everything within limits, all checks clean
  job_failed        terminator END with a non-zero exit status
  guest_crash       QEMU died or was killed, the guest panicked, did not power off, or left
                    no terminator (crash, aborted script, VMM death)
  disk_full         terminator FULL: the job ran out of scratch
  output_too_large  extracted output or serial output over its limit
  timeout           wall-clock limit reached; QEMU killed
  cancelled         cancel() or a signal; QEMU killed
  protocol_error    scratch or serial contradicts itself (bad digest, stale nonce, forged
                    or missing serial lines, unexpected devices)
  infra_error       staging, integrity (base changed) or teardown problem

Library: Executor(guest_elf, base_dir).run(JobSpec(...)) -> dict; Executor.cancel(job_id).
CLI:     executor.py run --guest ELF --base DIR --workspace DIR [--artifact NAME]... \
             [--timeout S] [--scratch-kib N] [--max-output-kib N] --out DIR -- ARGV...
Test-only fault injection: TIROL_P02_MUTATE=trust-serial|reuse-scratch|no-output-limit
(see check.sh; each must make a named test fail).
"""
import argparse
import hashlib
import json
import os
import re
import secrets
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import asdict, dataclass, field

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(REPO, "drivers", "virtio", "tools"))
import twv  # noqa: E402  (accepted F09 host tool: staging and extraction)

MACHINE = os.environ.get("TIROL_MACHINE", "virt-8.2")
SANDBOX = "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny"
# Allowlist: every QEMU option and its value. Anything else (virtfs, netdev, chardev, qmp,
# gdb, a NIC, another device) is refused before QEMU starts.
FIXED = {"-accel": "tcg", "-cpu": "max", "-smp": "1", "-display": "none", "-nic": "none",
         "-serial": "stdio", "-monitor": "none", "-global": "virtio-mmio.force-legacy=false",
         "-sandbox": SANDBOX, "-machine": f"{MACHINE},gic-version=3,virtualization=off,secure=off"}
FLAGS = {"-nodefaults", "-no-reboot"}
SECTOR = 512
MUTATE = set(filter(None, os.environ.get("TIROL_P02_MUTATE", "").split(",")))
RESERVED = {"job"}  # staged by the executor itself (F09 fixture profile)

PRECEDENCE = ["cancelled", "timeout", "infra_error", "output_too_large", "guest_crash",
              "protocol_error", "disk_full", "job_failed"]


@dataclass
class Limits:
    timeout_s: float = 120.0
    scratch_sectors: int = 2048          # 1 MiB writable scratch, including the header
    max_output_bytes: int = 512 * 1024   # approved artifacts + logs, as extracted
    max_artifact_bytes: int = 256 * 1024
    max_serial_bytes: int = 64 * 1024
    max_workspace_bytes: int = 1024 * 1024
    memory_mb: int = 256


@dataclass
class JobSpec:
    workspace: str                       # flat directory of regular files
    argv: list                           # F09 profile: ["f9-script", line, line, ...]
    artifacts: list = field(default_factory=list)   # approved output names
    limits: Limits = field(default_factory=Limits)
    out: str = ""                        # where logs, serial and approved artifacts go


class Refused(Exception):
    pass


def sha(data):
    return hashlib.sha256(data).hexdigest()


def sha_file(path):
    with open(path, "rb") as f:
        return sha(f.read())


def f9_script(argv):
    """C06 stub: the F09 fixture guest cannot exec a program yet, so argv is its script."""
    if not argv or argv[0] != "f9-script":
        raise Refused("F09 fixture profile runs argv ['f9-script', line, ...] only (C06 stub)")
    lines = argv[1:]
    for l in lines:
        if "\n" in l or "\r" in l or "\0" in l:
            raise Refused("argv element contains a line break or NUL")
    data = ("\n".join(lines) + "\n").encode()
    if len(data) > 4096:
        raise Refused("script over the guest's 4096-byte limit")
    return data


def qemu_argv(qemu, elf, drives, mem_mb):
    """drives: [(path, readonly)]. Raw images only; nothing else is attached."""
    a = [qemu, "-machine", f"{MACHINE},gic-version=3,virtualization=off,secure=off",
         "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", f"{mem_mb}M", "-display", "none",
         "-nodefaults", "-nic", "none", "-no-reboot", "-serial", "stdio", "-monitor", "none",
         "-global", "virtio-mmio.force-legacy=false", "-sandbox", SANDBOX]
    for i, (path, ro) in enumerate(drives):
        a += ["-drive", f"if=none,id=d{i},format=raw,file={path}" + (",readonly=on" if ro else ""),
              "-device", f"virtio-blk-device,drive=d{i}"]
    a += ["-kernel", elf]
    return a


def guard_argv(a, jobdir, base_img, guest):
    """Refuse anything that could give the guest a network, host directory or extra channel."""
    i, drives, devices, seen = 1, {}, [], set()
    while i < len(a):
        o = a[i]
        if o in FLAGS:
            seen.add(o)
            i += 1
            continue
        if i + 1 >= len(a):
            raise Refused(f"dangling option {o}")
        v = a[i + 1]
        if o in FIXED:
            if v != FIXED[o] or o in seen:
                raise Refused(f"option {o} {v} not allowed")
        elif o == "-m":
            if not re.fullmatch(r"\d{2,4}M", v):
                raise Refused(f"memory {v}")
        elif o == "-kernel":
            if os.path.realpath(v) != guest or "-kernel" in seen:
                raise Refused(f"kernel {v}")
        elif o == "-drive":
            opts = dict(kv.split("=", 1) for kv in v.split(","))
            if set(opts) - {"if", "id", "format", "file", "readonly"} or opts.get("if") != "none" \
                    or opts.get("format") != "raw" or opts.get("readonly", "on") != "on" or opts["id"] in drives:
                raise Refused(f"drive {v}")
            drives[opts["id"]] = (os.path.realpath(opts["file"]), opts.get("readonly") == "on")
        elif o == "-device":
            m = re.fullmatch(r"virtio-blk-device,drive=(d\d)", v)
            if not m:
                raise Refused(f"device {v}")
            devices.append(m.group(1))
        else:
            raise Refused(f"option {o} not allowed")
        seen.add(o)
        i += 2
    if seen != set(FIXED) | FLAGS | {"-m", "-kernel", "-drive", "-device"}:
        raise Refused(f"missing options: {sorted(set(FIXED) | FLAGS - seen)}")
    if sorted(devices) != sorted(drives) or len(devices) != 3:
        raise Refused(f"devices {devices} != drives {sorted(drives)}")
    want = {(os.path.realpath(base_img), True), (os.path.realpath(os.path.join(jobdir, "input.img")), True),
            (os.path.realpath(os.path.join(jobdir, "scratch.img")), False)}
    if set(drives.values()) != want:
        raise Refused(f"drives {sorted(drives.values())} are not base ro, input ro and this job's scratch rw")


class _Capped:
    """Drain a pipe into memory, keeping at most `cap` bytes; note overflow."""

    def __init__(self, pipe, cap, on_overflow):
        self.buf = bytearray()
        self.total = 0
        self.overflow = False
        self._t = threading.Thread(target=self._run, args=(pipe, cap, on_overflow), daemon=True)
        self._t.start()

    def _run(self, pipe, cap, on_overflow):
        while True:
            chunk = pipe.read1(65536) if hasattr(pipe, "read1") else pipe.read(65536)
            if not chunk:
                break
            self.total += len(chunk)
            room = cap - len(self.buf)
            if room > 0:
                self.buf += chunk[:room]
            if self.total > cap and not self.overflow:
                self.overflow = True
                on_overflow()

    def join(self):
        self._t.join(5)


def _inspect(pid, jobdir):
    """Snapshot what the live QEMU process holds: its environment and open descriptors."""
    try:
        with open(f"/proc/{pid}/environ", "rb") as f:
            env = f.read().split(b"\0")
        fds = []
        for fd in os.listdir(f"/proc/{pid}/fd"):
            try:
                target = os.readlink(f"/proc/{pid}/fd/{fd}")
                flags = 0
                with open(f"/proc/{pid}/fdinfo/{fd}") as fi:
                    for line in fi:
                        if line.startswith("flags:"):
                            flags = int(line.split()[1], 8)
                fds.append((target, flags & os.O_ACCMODE))
            except OSError:
                continue
    except OSError:
        return None
    files = [t for t, _ in fds if t.startswith("/")]
    writable_files = sorted({t for t, m in fds if t.startswith("/") and m != os.O_RDONLY
                             and not t.startswith("/dev/")})
    images = sorted({os.path.basename(t) for t in files if t.endswith(".img")})
    return {
        "env": sorted(e.decode("latin-1") for e in env if e),
        "sockets": sum(1 for t, _ in fds if t.startswith("socket:")),
        "writable_files": writable_files,
        "images_open": images,
        "jobdir": jobdir,
    }


def _merge(a, b):
    """Union of snapshots: anything QEMU ever held during the run counts."""
    if not b:
        return a
    if not a:
        return b
    return {"env": sorted(set(a["env"]) | set(b["env"])), "sockets": max(a["sockets"], b["sockets"]),
            "writable_files": sorted(set(a["writable_files"]) | set(b["writable_files"])),
            "images_open": sorted(set(a["images_open"]) | set(b["images_open"])), "jobdir": a["jobdir"],
            "snapshots": a.get("snapshots", 1) + 1}


class Executor:
    def __init__(self, guest_elf, base_dir, root=None, qemu=None):
        self.qemu = shutil.which(qemu or os.environ.get("QEMU", "qemu-system-aarch64"))
        if not self.qemu:
            raise Refused("qemu-system-aarch64 not found")
        self.guest = os.path.realpath(guest_elf)
        self.guest_sha = sha_file(self.guest)
        self.root = tempfile.mkdtemp(prefix="p02-exec-", dir=root)
        os.chmod(self.root, 0o700)
        self.base_img = os.path.join(self.root, "base.img")
        data = twv.stage("base", base_dir)
        with open(self.base_img, "xb") as f:
            f.write(data)
        os.chmod(self.base_img, 0o444)
        self.base_sha = sha(data)
        self._lock = threading.Lock()
        self._live = {}          # job_id -> (Popen, cancel Event)
        self._shared_scratch = None  # only used by the reuse-scratch mutation

    # -- public API ---------------------------------------------------------------------
    def cancel(self, job_id):
        with self._lock:
            live = self._live.get(job_id)
        if not live:
            return False
        live[1].set()
        return True

    def live_jobs(self):
        with self._lock:
            return list(self._live)

    def close(self):
        for j in self.live_jobs():
            self.cancel(j)
        shutil.rmtree(self.root, ignore_errors=True)

    def run(self, spec, job_id=None, on_start=None):
        job_id = job_id or secrets.token_hex(8)
        lim = spec.limits
        res = {"job_id": job_id, "verdict": None, "reasons": [], "argv": list(spec.argv),
               "limits": asdict(lim), "guest_sha256": self.guest_sha, "base_sha256": self.base_sha}
        reasons = res["reasons"]
        cancel = threading.Event()
        with self._lock:
            self._live[job_id] = (None, cancel)
        jobdir = tempfile.mkdtemp(prefix=f"job-{job_id}-", dir=self.root)
        os.chmod(jobdir, 0o700)
        res["jobdir"] = jobdir
        proc = None
        try:
            try:
                inp, scratch, nonce = self._stage(spec, jobdir, res)
            except (Refused, twv.Bad, OSError) as e:
                reasons.append(("infra_error", f"staging: {e}"))
                return res
            drives = [(self.base_img, True), (inp, True), (scratch, False)]
            argv = qemu_argv(self.qemu, self.guest, drives, lim.memory_mb)
            try:
                guard_argv(argv, jobdir, self.base_img, self.guest)
            except Refused as e:
                reasons.append(("infra_error", str(e)))
                return res
            res["qemu_argv"] = argv
            env = {"PATH": os.path.dirname(self.qemu) + ":/usr/bin:/bin", "LC_ALL": "C"}
            t0 = time.monotonic()
            proc = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                    stderr=subprocess.PIPE, env=env, cwd=jobdir,
                                    start_new_session=True, close_fds=True)
            with self._lock:
                self._live[job_id] = (proc, cancel)
            kill = lambda: _kill(proc)  # noqa: E731
            out = _Capped(proc.stdout, lim.max_serial_bytes, kill)
            err = _Capped(proc.stderr, 16 * 1024, kill)
            if on_start:
                on_start(job_id, proc)
            deadline = t0 + lim.timeout_s
            timed_out = False
            iso = None
            while proc.poll() is None:
                iso = _merge(iso, _inspect(proc.pid, jobdir))
                if cancel.is_set():
                    kill()
                    break
                if time.monotonic() >= deadline:
                    timed_out = True
                    kill()
                    break
                time.sleep(0.005 if time.monotonic() - t0 < 2 else 0.02)
            rc = proc.wait()
            out.join()
            err.join()
            proc.stdout.close()
            proc.stderr.close()
            res["seconds"] = round(time.monotonic() - t0, 2)
            res["qemu_rc"] = rc
            res["serial"] = bytes(out.buf).decode("latin-1")
            res["serial_bytes"] = out.total
            res["qemu_stderr"] = bytes(err.buf).decode("latin-1")[-2000:]
            res["isolation"] = iso
            if cancel.is_set():
                reasons.append(("cancelled", "cancelled"))
            if timed_out:
                reasons.append(("timeout", f"no power-off within {lim.timeout_s}s"))
            if out.overflow:
                reasons.append(("output_too_large", f"serial over {lim.max_serial_bytes} bytes"))
            if sha_file(self.base_img) != self.base_sha:
                reasons.append(("infra_error", "base image changed"))
            if sha_file(inp) != res["input_sha256"]:
                reasons.append(("infra_error", "input image changed"))
            self._classify(res, rc, scratch, nonce, spec)
        finally:
            if proc and proc.poll() is None:
                _kill(proc)
                proc.wait()
            with self._lock:
                self._live.pop(job_id, None)
            self._teardown(jobdir, res)
            self._finish(res)
        return res

    # -- steps --------------------------------------------------------------------------
    def _stage(self, spec, jobdir, res):
        lim = spec.limits
        ws = spec.workspace
        st = os.lstat(ws)
        if not stat.S_ISDIR(st.st_mode):
            raise Refused("workspace is not a directory")
        total = 0
        stage = os.path.join(jobdir, "stage")
        os.mkdir(stage, 0o700)
        for n in sorted(os.listdir(ws)):
            p = os.path.join(ws, n)
            s = os.lstat(p)
            if not stat.S_ISREG(s.st_mode):
                raise Refused(f"workspace entry {n!r} is not a regular file")
            if n in RESERVED:
                raise Refused(f"workspace entry {n!r} is reserved")
            if not twv.name_ok(n.encode()):
                raise Refused(f"workspace name {n!r} not allowed")
            total += s.st_size
            if total > lim.max_workspace_bytes:
                raise Refused(f"workspace over {lim.max_workspace_bytes} bytes")
            shutil.copyfile(p, os.path.join(stage, n), follow_symlinks=False)
        with open(os.path.join(stage, "job"), "xb") as f:
            f.write(f9_script(spec.argv))
        data = twv.stage("input", stage)
        shutil.rmtree(stage)
        inp = os.path.join(jobdir, "input.img")
        with open(inp, "xb") as f:
            f.write(data)
        os.chmod(inp, 0o444)
        res["input_sha256"] = sha(data)
        if lim.scratch_sectors < 4 or lim.scratch_sectors > 1 << 17:
            raise Refused("scratch_sectors out of range 4..131072")
        if "reuse-scratch" in MUTATE:
            # Fault injection: keep one scratch image and nonce across jobs (must be caught).
            if self._shared_scratch is None:
                p = os.path.join(self.root, "shared-scratch.img")
                n = bytes(16)
                with open(p, "wb") as f:
                    f.write(twv.scratch(lim.scratch_sectors, n))
                self._shared_scratch = (p, n)
            src, nonce = self._shared_scratch
            scratch = os.path.join(jobdir, "scratch.img")
            os.link(src, scratch)
        else:
            nonce = secrets.token_bytes(16)
            scratch = os.path.join(jobdir, "scratch.img")
            with open(scratch, "xb") as f:
                f.write(twv.scratch(lim.scratch_sectors, nonce))
        res["nonce"] = nonce.hex()
        return inp, scratch, nonce

    def _classify(self, res, rc, scratch, nonce, spec):
        reasons = res["reasons"]
        lim = spec.limits
        lines = [l for l in res["serial"].splitlines() if l.startswith("F9 ")]
        if rc != 0:
            reasons.append(("guest_crash", f"qemu exit {rc}"))
        if not lines or lines[0] != "F9 BOOT":
            reasons.append(("guest_crash", "no boot line"))
        if not lines or lines[-1] != "F9 OFF":
            reasons.append(("guest_crash", "guest did not power off"))
        if any(l.startswith("F9 PANIC") for l in lines):
            reasons.append(("guest_crash", "guest panic"))
        jobl = [l for l in lines if l.startswith("F9 JOB")]
        devs = sorted(l.split()[3] + " ro=" + l.split()[-1][-1]
                      for l in lines if l.startswith("F9 DEV ") and len(l.split()) >= 5)
        res["serial_devices"] = devs
        if "trust-serial" in MUTATE:
            # Fault injection: believe the guest's own report (must be caught by the forge test).
            m = jobl and re.fullmatch(r"F9 JOB END status=(\d+) records=\d+ resets=\d+", jobl[0])
            res["exit_status"] = int(m.group(1)) if m else None
            if not m:
                reasons.append(("guest_crash", "no END line"))
            elif res["exit_status"]:
                reasons.append(("job_failed", f"exit {res['exit_status']}"))
            return
        try:
            with open(scratch, "rb") as f:
                img = f.read()
            x = twv.extract(img, nonce)
        except twv.Bad as e:
            kind = "guest_crash" if "terminator" in str(e) else "protocol_error"
            reasons.append((kind, f"scratch: {e}"))
            return
        res["records"] = x["records"]
        res["exit_status"] = x["status"] if x["state"] == "end" else None
        if devs != ["base ro=1", "input ro=1", "scratch ro=0"]:
            reasons.append(("protocol_error", f"unexpected devices {devs}"))
        if x["state"] == "full":
            reasons.append(("disk_full", f"scratch full, {x['status']} bytes refused"))
            want = "F9 JOB FULL"
        else:
            if x["status"] != 0:
                reasons.append(("job_failed", f"exit {x['status']}"))
            want = None
        if want and jobl != [want]:
            reasons.append(("protocol_error", f"serial {jobl} != {want}"))
        if not want:
            m = len(jobl) == 1 and re.fullmatch(r"F9 JOB END status=(\d+) records=(\d+) resets=\d+", jobl[0])
            if not m or int(m.group(1)) != x["status"] or int(m.group(2)) != x["records"]:
                reasons.append(("protocol_error", f"serial {jobl} disagrees with scratch"))
        files = {k.decode(): v for k, v in x["files"].items()}
        logs = x["logs"]
        total = sum(len(v) for v in files.values()) + sum(len(l) for l in logs)
        big = [n for n, v in files.items() if len(v) > lim.max_artifact_bytes]
        res["output_bytes"] = total
        if "no-output-limit" not in MUTATE:
            if total > lim.max_output_bytes:
                reasons.append(("output_too_large", f"output {total} > {lim.max_output_bytes} bytes"))
            if big:
                reasons.append(("output_too_large", f"artifacts over {lim.max_artifact_bytes} bytes: {big}"))
        approved = set(spec.artifacts)
        res["dropped"] = sorted(n for n in files if n not in approved)
        res["missing"] = sorted(n for n in approved if n not in files)
        res["logs"] = [l.decode("latin-1") for l in logs]
        res["_files"] = {n: v for n, v in files.items() if n in approved}

    def _teardown(self, jobdir, res):
        shutil.rmtree(jobdir, ignore_errors=True)
        gone = not os.path.exists(jobdir)
        res["teardown"] = {"jobdir_removed": gone,
                           "root_after": sorted(os.listdir(self.root))}
        if not gone:
            res["reasons"].append(("infra_error", "job directory not removed"))

    def _finish(self, res):
        reasons = res["reasons"]
        kinds = [k for k, _ in reasons]
        res["verdict"] = next((k for k in PRECEDENCE if k in kinds), "success" if not kinds else kinds[0])
        if res["verdict"] == "success" and res.get("exit_status") != 0:
            res["verdict"] = "protocol_error"  # belt and braces: success needs a real exit 0
            reasons.append(("protocol_error", "no exit status"))
        res["reasons"] = [f"{k}: {m}" for k, m in reasons]
        files = res.pop("_files", {})
        res["artifacts"] = {}
        # Approved artifacts leave only for a completed job (success or a plain non-zero exit).
        if res["verdict"] in ("success", "job_failed"):
            res["artifacts"] = {n: {"sha256": sha(v), "bytes": len(v)} for n, v in sorted(files.items())}
        res["_artifact_bytes"] = files if res["verdict"] in ("success", "job_failed") else {}


def _kill(proc):
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass


def write_out(res, out):
    """Write result.json, serial.txt, logs.txt and approved artifacts under `out`."""
    os.makedirs(out, exist_ok=True)
    files = res.pop("_artifact_bytes", {})
    if files:
        os.makedirs(os.path.join(out, "artifacts"), exist_ok=True)
        for n, v in files.items():
            with open(os.path.join(out, "artifacts", n), "wb") as f:
                f.write(v)
    with open(os.path.join(out, "serial.txt"), "w") as f:
        f.write(res.get("serial", ""))
    with open(os.path.join(out, "logs.txt"), "w") as f:
        f.write("".join(l + "\n" for l in res.get("logs", [])))
    with open(os.path.join(out, "result.json"), "w") as f:
        json.dump({k: v for k, v in res.items() if k != "serial"}, f, indent=1, sort_keys=True)
        f.write("\n")


DEFAULT_GUEST = os.path.join(REPO, "build/f09/aarch64-unknown-none-softfloat/release/tirol-virtio")
DEFAULT_BASE = os.path.join(REPO, "drivers/virtio/vectors/base")
BLOCKED = 3  # exit code: the request needs a guest capability that is not accepted yet


def from_request(path):
    """Request file (JSON): {"v": 0, "workspace": DIR, "argv": [...], "artifacts": [...],
    "limits": {...}, "guest": ELF, "base": DIR}. guest and base default to the F09 fixture.
    A request whose argv is a real program, or a list of stage argvs (P03), is refused as
    blocked: running it needs C06 guest exec and an F09 VFS mount (see README, Stubs)."""
    with open(path) as f:
        req = json.load(f)
    argv = req.get("argv")
    if not isinstance(argv, list) or not argv or not all(isinstance(x, str) for x in argv) \
            or argv[0] != "f9-script":
        raise Refused("blocked: the request runs a real program; the only guest profile on this base "
                      "is the F09 fixture (argv ['f9-script', ...]). Needs C06 (guest exec) and an F09 "
                      "VFS mount child; network deny is enforced regardless.")
    known = set(Limits.__dataclass_fields__)
    lim = Limits(**{k: v for k, v in (req.get("limits") or {}).items() if k in known})
    ws = req.get("workspace")
    if not ws:
        raise Refused("request has no workspace")
    return (req.get("guest") or DEFAULT_GUEST, req.get("base") or DEFAULT_BASE,
            JobSpec(ws, argv, list(req.get("artifacts") or []), lim))


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--request", help="JSON request file (see from_request)")
    r.add_argument("--guest", default=DEFAULT_GUEST)
    r.add_argument("--base", default=DEFAULT_BASE)
    r.add_argument("--workspace")
    r.add_argument("--artifact", action="append", default=[])
    r.add_argument("--timeout", type=float, default=120)
    r.add_argument("--scratch-kib", type=int, default=1024)
    r.add_argument("--max-output-kib", type=int, default=512)
    r.add_argument("--out", required=True)
    r.add_argument("argv", nargs="*")
    a = ap.parse_args(argv)
    try:
        if a.request:
            guest, base, spec = from_request(a.request)
        else:
            if not a.workspace or not a.argv:
                ap.error("run needs --request, or --workspace and ARGV")
            guest, base = a.guest, a.base
            spec = JobSpec(a.workspace, a.argv, a.artifact,
                           Limits(timeout_s=a.timeout, scratch_sectors=a.scratch_kib * 2,
                                  max_output_bytes=a.max_output_kib * 1024))
        ex = Executor(guest, base)
    except (Refused, OSError, ValueError, TypeError, twv.Bad) as e:
        print(f"executor: {e}", file=sys.stderr)
        return BLOCKED if str(e).startswith("blocked") else 2
    job_id = secrets.token_hex(8)
    for sig in (signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, lambda *_: ex.cancel(job_id))
    try:
        res = ex.run(spec, job_id=job_id)
    finally:
        ex.close()
    write_out(res, a.out)
    print(json.dumps({"job_id": res["job_id"], "verdict": res["verdict"], "reasons": res["reasons"],
                      "artifacts": res["artifacts"]}, indent=1))
    return 0 if res["verdict"] == "success" else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
