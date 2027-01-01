"""T0 verdict runner for G1: launch a process, hand it a fresh challenge, judge its v0 serial.

Separate from the trusted boot probe in boot.py, which stays unchanged. The verdict is a pure
function of the recorded event stream (ordered serial/stderr chunks plus how the run stopped),
so `replay` re-derives every verdict, including harness failures, from the record alone.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import selectors
import shutil
import subprocess
import sys
import tempfile
import time

V = 0
KIND = "tirol-t0-run"
CHALLENGE_LEN = 16
PAGE_SHIFT = 14
PLACEHOLDER = "{challenge}"

# Expected success sequence from docs/contracts.md (v0). CHALLENGE is replaced by the fresh hex.
G1_SUCCESS = [
    "T0 BOOT 14",
    "T0 START 1",
    "T0 DATA 1 1 CHALLENGE",
    "T0 EXIT 1 37",
    "T0 START 2",
    "T0 FAULT 2 GUARD",
    "T0 START 3",
    "T0 DATA 3 1 CHALLENGE",
    "T0 EXIT 3 37",
    "T0 CLEAN 0 0",
    "T0 END",
]
SEQUENCES = {"g1-success": G1_SUCCESS}

LIMITS = {
    "serial_bytes": 64 * 1024,   # whole serial transcript
    "stderr_bytes": 16 * 1024,   # host process diagnostics, never parsed as records
    "chatter_bytes": 16 * 1024,  # firmware output before the first record
    "chatter_line": 1024,
    "record_line": 1100,         # fits a 512-byte DATA payload
    "data_bytes": 512,
}

PASS, BOOT, GUEST, HARNESS = "pass", "boot_failure", "guest_failure", "harness_failure"
STOPS = ("end", "eof", "timeout")
HARNESS_STOPS = ("launch_error", "challenge_error", "harness_error", "profile_error")

LAUNCH = r"[1-9][0-9]{0,8}"
GRAMMAR = {
    "BOOT": [r"[1-9][0-9]?"],
    "START": [LAUNCH],
    "DATA": [LAUNCH, r"0|[1-9][0-9]{0,4}", r"(?:[0-9a-f]{2})+"],
    "EXIT": [LAUNCH, r"0|[1-9][0-9]{0,2}"],
    "FAULT": [LAUNCH, r"[A-Z][A-Z0-9_]{0,31}"],
    # Proposed (not yet in contracts v0): an unknown call stays observable without ending the launch.
    "UNSUPPORTED": [LAUNCH, r"[0-9a-z_]{1,32}"],
    "CLEAN": [r"0|-?[1-9][0-9]{0,9}", r"0|-?[1-9][0-9]{0,9}"],
    "END": [],
}
TERMINAL = ("EXIT", "FAULT")
PANIC_RE = re.compile(rb"panic", re.IGNORECASE)


def derive_challenge(seed):
    """Fresh per-run challenge; recording the seed lets a replay check it was not altered."""
    return hashlib.sha256(b"tirol-t0-challenge-v0\0" + seed).digest()[:CHALLENGE_LEN]


def verdict(klass, reason, detail="", line=None):
    return {"status": "pass" if klass == PASS else "fail", "class": klass,
            "reason": reason, "detail": detail, "line": line}


class Judge:
    """Incremental, deterministic judge of one T0 run. feed() may return an early verdict."""

    def __init__(self, challenge, expected, limits=None, stale=()):
        if len(challenge) != CHALLENGE_LEN:
            raise ValueError("challenge must be 16 bytes")
        self.limits = dict(LIMITS, **(limits or {}))
        self.hex = challenge.hex()
        self.expected = [line.replace("CHALLENGE", self.hex) for line in expected]
        self.stale = {bytes.fromhex(s) if isinstance(s, str) else bytes(s) for s in stale}
        self.stale.discard(challenge)
        self.buf = bytearray()
        self.total = {"serial": 0, "stderr": 0}
        self.chatter = 0
        self.line = 0
        self.booted = self.ended = False
        self.index = 0
        self.open = None
        self.last = 0
        self.done = set()
        self.result = None

    @property
    def klass(self):
        return GUEST if self.booted else BOOT

    def _fail(self, reason, detail="", klass=None):
        self.result = verdict(klass or self.klass, reason, detail, self.line or None)
        return self.result

    def feed(self, channel, data):
        if self.result:
            return self.result
        self.total[channel] += len(data)
        if self.total[channel] > self.limits[f"{channel}_bytes"]:
            return self._fail("excessive_output", f"{channel} exceeded "
                              f"{self.limits[channel + '_bytes']} bytes")
        if channel != "serial" or not data:
            return None
        if self.ended:
            return self._fail("extra_after_end", repr(bytes(data[:64])))
        self.buf.extend(data)
        while not self.result:
            cut = self.buf.find(b"\n")
            if cut < 0:
                break
            raw = bytes(self.buf[:cut])
            del self.buf[:cut + 1]
            self.line += 1
            self._line(raw[:-1] if raw.endswith(b"\r") else raw)
            if self.ended and self.buf and not self.result:
                self._fail("extra_after_end", repr(bytes(self.buf[:64])))
        if not self.result:
            cap = self.limits["record_line" if self.booted else "chatter_line"]
            if len(self.buf) > cap:
                self.line += 1
                self._fail("line_too_long", f"line over {cap} bytes")
        return self.result

    def finish(self, stop, detail=""):
        if self.result:
            return self.result
        if stop in HARNESS_STOPS:
            self.result = verdict(HARNESS, stop, detail)
        elif stop not in STOPS:
            raise ValueError(f"unknown stop {stop!r}")
        elif self.ended:
            self.result = verdict(PASS, "pass", f"{len(self.expected)} records")
        elif stop == "timeout":
            part = f"; partial line {bytes(self.buf[:64])!r}" if self.buf else ""
            self._fail("boot_timeout" if not self.booted else "timeout",
                       f"no {'BOOT' if not self.booted else 'END'} before deadline{part}")
        elif self.buf:
            self.line += 1
            self._fail("truncated_record", repr(bytes(self.buf[:64])))
        elif not self.booted:
            self._fail("boot_eof", "process closed serial before T0 BOOT")
        else:
            self._fail("missing_end", "process closed serial before T0 END")
        return self.result

    # -- one complete line -------------------------------------------------------------------

    def _line(self, raw):
        if not self.booted:
            return self._chatter(raw)
        if any(b < 0x20 or b > 0x7e for b in raw):
            return self._fail("malformed_record", f"non-printable bytes {raw[:64]!r}")
        text = raw.decode("ascii")
        if not text.startswith("T0 ") and text != "T0":
            if PANIC_RE.search(raw):
                return self._fail("panic", text[:120])
            return self._fail("untyped_output", text[:120])
        record = self._parse(text)
        if record is None:
            return None
        if not self._sequence(record):
            self._template(text, record)

    def _chatter(self, raw):
        if raw.startswith(b"T0 ") or raw == b"T0":
            try:
                text = raw.decode("ascii")
            except UnicodeDecodeError:
                return self._fail("malformed_record", repr(raw[:64]))
            record = self._parse(text)
            if record is None:
                return None
            if record[0] == "PANIC":
                return self._fail("panic", text[:120])
            if record[0] != "BOOT":
                return self._fail("record_before_boot", text[:120])
            if int(record[1]) != PAGE_SHIFT:
                return self._fail("page_shift", f"page shift {record[1]}, need {PAGE_SHIFT}")
            if self.expected[:1] != [text]:
                return self._fail("unexpected_record", f"got {text!r}, want {self.expected[:1]}")
            self.booted = True
            self.index = 1
            return None
        self.chatter += len(raw) + 1
        if self.chatter > self.limits["chatter_bytes"]:
            return self._fail("excessive_output", "firmware chatter over limit")
        if PANIC_RE.search(raw):
            return self._fail("panic", repr(raw[:120]))
        return None

    def _parse(self, text):
        fields = text.split(" ")
        kind = fields[1] if len(fields) > 1 else ""
        if kind == "PANIC":
            return ("PANIC",)
        spec = GRAMMAR.get(kind)
        if spec is None or len(fields) != 2 + len(spec) or not all(
                re.fullmatch(p, f) for p, f in zip(spec, fields[2:])):
            self._fail("malformed_record", text[:120])
            return None
        if kind == "EXIT" and int(fields[3]) > 255:
            self._fail("malformed_record", text[:120])
            return None
        if kind == "DATA" and len(fields[4]) // 2 > self.limits["data_bytes"]:
            self._fail("excessive_output", "DATA payload over limit")
            return None
        return tuple(fields[1:])

    def _sequence(self, record):
        """Protocol invariants that hold for every expected sequence. True if it failed."""
        kind = record[0]
        if kind == "PANIC":
            return bool(self._fail("panic", " ".join(record)))
        if kind == "BOOT":
            return bool(self._fail("duplicate_boot", "second T0 BOOT"))
        if kind in ("START", "DATA", "EXIT", "FAULT", "UNSUPPORTED"):
            n = int(record[1])
            if kind == "START":
                if self.open is not None:
                    return bool(self._fail("missing_terminal", f"launch {self.open} never ended"))
                if n != self.last + 1:
                    return bool(self._fail("bad_launch", f"START {n} after {self.last}"))
                self.open = self.last = n
                return False
            if n in self.done and kind in TERMINAL:
                return bool(self._fail("duplicate_terminal", f"launch {n} ended twice"))
            if n != self.open:
                return bool(self._fail("bad_launch", f"{kind} for launch {n}, open {self.open}"))
            if kind in TERMINAL:
                self.done.add(n)
                self.open = None
            return False
        if self.open is not None:  # CLEAN or END
            return bool(self._fail("missing_terminal", f"launch {self.open} never ended"))
        if kind == "END":
            self.ended = True
        return False

    def _template(self, text, record):
        want = self.expected[self.index] if self.index < len(self.expected) else None
        if text == want:
            self.index += 1
            if self.ended and self.index != len(self.expected):
                self._fail("missing_record", "END before expected records")
            return
        self.ended = False
        got = f"got {text!r}, want {want!r}"
        w = want.split(" ")[1:] if want else []
        kind = record[0]
        if want is None:
            return self._fail("unexpected_record", got)
        if kind == "UNSUPPORTED":
            return self._fail("unsupported", got)
        if kind == "DATA" and w[:3] == ["DATA", record[1], record[2]]:
            payload, need = bytes.fromhex(record[3]), bytes.fromhex(w[3])
            if payload in self.stale:
                return self._fail("stale_challenge", got)
            if len(payload) < len(need) and need.startswith(payload):
                return self._fail("short_data", got)
            return self._fail("wrong_challenge", got)
        if kind in TERMINAL and w and w[0] in TERMINAL and w[1] == record[1]:
            return self._fail("wrong_status", got)
        if kind == "CLEAN" and w[:1] == ["CLEAN"]:
            return self._fail("cleanup_delta", got)
        if self.index and text == self.expected[self.index - 1]:
            return self._fail("duplicate_record", got)
        if kind == "END":
            return self._fail("missing_record", got)
        return self._fail("unexpected_record", got)


# -- live runs -------------------------------------------------------------------------------

class HarnessError(Exception):
    pass


def write_record(path, record):
    """Records are never overwritten: an existing file is a stale log, not evidence of this run."""
    data = json.dumps(record, indent=1, sort_keys=True).encode() + b"\n"
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
    with os.fdopen(fd, "wb") as f:
        f.write(data)


def run(template, out, *, expected=G1_SUCCESS, profile=None, timeout=30.0, seed=None,
        stale=(), limits=None, grace=0.25, preflight=None):
    """Launch `template` with {challenge} replaced by a fresh reserved file, write one record."""
    if not math.isfinite(timeout) or timeout <= 0:
        raise ValueError("timeout must be finite and positive")
    if not any(PLACEHOLDER in arg for arg in template):
        raise ValueError(f"command must pass the challenge file as {PLACEHOLDER}")
    out = Path(out)
    if out.exists():
        raise HarnessError(f"stale record {out} exists; refusing to reuse it")
    seed = os.urandom(32) if seed is None else bytes(seed)
    challenge = derive_challenge(seed)
    judge = Judge(challenge, expected, limits, stale)
    events, stop, detail, rc, after_end = [], None, "", None, None
    start = time.monotonic()
    work = Path(tempfile.mkdtemp(prefix="tirol-t0-"))
    command = list(template)
    try:
        try:
            path = work / "challenge.bin"
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o400)
            with os.fdopen(fd, "wb") as f:
                f.write(challenge)
                f.flush()
                os.fsync(f.fileno())
            command = [arg.replace(PLACEHOLDER, str(path)) for arg in template]
        except OSError as exc:
            stop, detail = "challenge_error", str(exc)
        if stop is None and preflight:
            problem = preflight()
            if problem:
                stop, detail = "profile_error", problem
        if stop is None:
            stop, detail, rc, after_end = _drive(command, judge, events, timeout, grace, start)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    result = judge.finish(stop, detail)
    serial = b"".join(bytes.fromhex(e[2]) for e in events if e[0] == "serial")
    record = {
        "v": V, "kind": KIND,
        "profile": dict(profile or {"name": "process"}, limits=judge.limits),
        "command": command, "template": list(template),
        "seed": seed.hex(), "challenge": challenge.hex(),
        "expected": list(expected), "stale": sorted(s.hex() for s in judge.stale),
        "events": events, "serial_sha256": hashlib.sha256(serial).hexdigest(),
        "stop": stop, "stop_detail": detail, "after_end": after_end,
        # Recorded for diagnosis only; never used for the guest status.
        "process_returncode": rc,
        "elapsed_s": round(time.monotonic() - start, 3),
        "verdict": result,
    }
    write_record(out, record)
    return record


def _drive(command, judge, events, timeout, grace, start):
    deadline = start + timeout
    try:
        proc = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, bufsize=0)
    except OSError as exc:
        return "launch_error", str(exc), None, None
    stop, detail, after_end = None, "", None
    with proc:
        try:
            with selectors.DefaultSelector() as poll:
                poll.register(proc.stdout, selectors.EVENT_READ, "serial")
                poll.register(proc.stderr, selectors.EVENT_READ, "stderr")
                while stop is None:
                    left = deadline - time.monotonic()
                    if left <= 0:
                        stop = "end" if judge.ended else "timeout"
                        break
                    if not poll.get_map():
                        stop = "end" if judge.ended else "eof"
                        break
                    for key, _ in poll.select(left):
                        data = os.read(key.fd, 4096)
                        if not data:
                            poll.unregister(key.fileobj)
                            continue
                        events.append([key.data, round(time.monotonic() - start, 4), data.hex()])
                        was_ended = judge.ended
                        if judge.feed(key.data, data):
                            stop = "verdict"  # fixed by a complete record; finish() keeps it
                            break
                        if judge.ended and not was_ended:
                            deadline = min(deadline, time.monotonic() + grace)
        except Exception as exc:  # noqa: BLE001 - any runner fault is a harness failure
            stop, detail = "harness_error", f"{type(exc).__name__}: {exc}"
        finally:
            exited = proc.poll() is not None
            if not exited:
                proc.terminate()
                try:
                    proc.wait(timeout=1)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
            if judge.ended:
                after_end = "guest_exit" if exited else "host_stop"
    return stop, detail, proc.returncode, after_end


# -- replay ----------------------------------------------------------------------------------

def replay(record):
    """Re-derive the verdict from a record. Returns (verdict, problems)."""
    problems = []
    if record.get("v") != V or record.get("kind") != KIND:
        return None, ["not a v0 T0 run record"]
    seed, challenge = bytes.fromhex(record["seed"]), bytes.fromhex(record["challenge"])
    if derive_challenge(seed) != challenge:
        problems.append("challenge does not derive from seed")
    serial = b"".join(bytes.fromhex(e[2]) for e in record["events"] if e[0] == "serial")
    if hashlib.sha256(serial).hexdigest() != record["serial_sha256"]:
        problems.append("serial transcript hash mismatch")
    limits = record["profile"].get("limits")
    judge = Judge(challenge, record["expected"], limits, record.get("stale", ()))
    result = None
    for channel, _, data in record["events"]:
        result = judge.feed(channel, bytes.fromhex(data))
        if result:
            break
    result = result or judge.finish(record["stop"], record.get("stop_detail", ""))
    if result != record["verdict"]:
        problems.append(f"verdict differs: recorded {record['verdict']}, replay {result}")
    return result, problems


# -- QEMU profile ----------------------------------------------------------------------------

def qemu_command(elf, input_addr, ram=512):
    """virt TCG command; QEMU's generic loader puts the challenge file at the reserved page."""
    machine = os.environ.get("TIROL_MACHINE", "virt-8.2")
    command = [
        os.environ.get("QEMU", "qemu-system-aarch64"),
        "-machine", machine + ",gic-version=3,virtualization=off,secure=off",
        "-accel", "tcg", "-cpu", "max", "-smp", "1", "-m", f"{ram}M",
        "-display", "none", "-monitor", "none", "-serial", "stdio",
        "-nic", "none", "-no-reboot", "-kernel", str(elf),
        "-device", f"loader,file={PLACEHOLDER},addr={input_addr:#x},force-raw=on",
    ]
    profile = {"name": "qemu-virt-tcg", "qemu": command[0], "machine": machine, "cpu": "max", "ram_mib": ram,
               "input_addr": f"{input_addr:#x}", "elf": str(elf)}
    if Path(elf).is_file():
        profile["elf_sha256"] = hashlib.sha256(Path(elf).read_bytes()).hexdigest()
    return command, profile


def qemu_preflight(qemu, machine):
    """A missing emulator or board is a harness/profile failure, not a guest that failed to boot."""
    def check():
        try:
            done = subprocess.run([qemu, "-machine", "help"], capture_output=True, timeout=10,
                                  stdin=subprocess.DEVNULL)
            version = subprocess.run([qemu, "--version"], capture_output=True, timeout=10,
                                     stdin=subprocess.DEVNULL).stdout.decode(errors="replace")
        except (OSError, subprocess.TimeoutExpired) as exc:
            return f"cannot run {qemu}: {exc}"
        boards = {line.split()[0] for line in done.stdout.decode(errors="replace").splitlines()
                  if line.strip()}
        if machine not in boards:
            return f"board {machine} not offered by {version.splitlines()[:1]}"
        return None
    return check


def _load_expected(args):
    if args.expect_file:
        lines = json.loads(Path(args.expect_file).read_text())
        if not (isinstance(lines, list) and lines and all(isinstance(x, str) for x in lines)):
            raise ValueError("expect file must be a JSON list of record lines")
        return lines
    return SEQUENCES[args.expect]


def _stale(paths):
    out = []
    for p in paths:
        out.append(json.loads(Path(p).read_text())["challenge"])
    return out


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name in ("run", "qemu"):
        p = sub.add_parser(name)
        p.add_argument("--out", required=True, type=Path, help="new record file")
        p.add_argument("--timeout", type=float, default=30)
        p.add_argument("--seed", help="hex seed (replays and vectors only; default random)")
        p.add_argument("--expect", default="g1-success", choices=sorted(SEQUENCES))
        p.add_argument("--expect-file", help="JSON list of expected lines")
        p.add_argument("--stale", action="append", default=[], help="earlier record")
        if name == "qemu":
            p.add_argument("elf", type=Path)
            p.add_argument("--input-addr", required=True, type=lambda s: int(s, 0))
            p.add_argument("--ram", type=int, default=512)
        else:
            p.add_argument("command", nargs=argparse.REMAINDER)
    p = sub.add_parser("replay")
    p.add_argument("records", nargs="+", type=Path)
    args = parser.parse_args(argv)

    if args.cmd == "replay":
        bad = 0
        for path in args.records:
            result, problems = replay(json.loads(path.read_text()))
            state = "reproduced" if not problems else "NOT REPRODUCED"
            print(f"{path}: {state} {result and result['class']} {result and result['reason']}")
            for p in problems:
                print(f"  {p}")
            bad += bool(problems)
        return 3 if bad else 0
    try:
        expected = _load_expected(args)
        seed = bytes.fromhex(args.seed) if args.seed else None
        if args.cmd == "qemu":
            template, profile = qemu_command(args.elf, args.input_addr, args.ram)
            preflight = qemu_preflight(template[0], profile["machine"])
        else:
            template = args.command[1:] if args.command[:1] == ["--"] else args.command
            profile, preflight = {"name": "process"}, None
        record = run(template, args.out, expected=expected, profile=profile,
                     timeout=args.timeout, seed=seed, stale=_stale(args.stale),
                     preflight=preflight)
    except (HarnessError, ValueError, OSError, KeyError) as exc:
        print(f"harness_failure: {exc}", file=sys.stderr)
        return 2
    v = record["verdict"]
    print(f"{v['class']} {v['reason']} {v['detail']}".rstrip())
    return {PASS: 0, BOOT: 1, GUEST: 1}.get(v["class"], 2)


if __name__ == "__main__":
    sys.exit(main())
