"""I05 short, UTF-8 serial sessions and asciicast v2 comparison."""
import argparse
import codecs
import hashlib
import json
import math
import os
from pathlib import Path
import pty
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from qa.runner import t0

SCRIPT = (HERE / "i05.json").read_bytes()
STEPS = json.loads(SCRIPT)["steps"]
DIGEST = hashlib.sha256(SCRIPT).hexdigest()
PROMPT = "I05> "
LIMIT = 1 << 20
ADDR = 0x41000000


def require(ok, message):
    if not ok:
        raise ValueError(message)


def keys(step):
    if "key" in step:
        return {"^Z": "\x1a", "^C": "\x03"}[step["key"]]
    return step["line"] + "\r"


def header(kind, seed, **extra):
    return {"version": 2, "width": 80, "height": 24,
            "i05": dict(v=0, kind=kind, seed=seed.hex(),
                        challenge=t0.derive_challenge(seed).hex(), **extra)}


def save(path, meta, events):
    with path.open("x", encoding="utf8", newline="\n") as out:
        for row in [meta, *events]:
            print(json.dumps(row, separators=(",", ":")), file=out)
    print(path, meta["i05"]["kind"], meta["i05"]["challenge"])


def boot(elf, path):
    command, profile = t0.qemu_command(elf, ADDR)
    record = t0.run(command, str(path) + ".json", profile=profile, timeout=10,
                    preflight=t0.qemu_preflight(command[0], profile["machine"]))
    result, problems = t0.replay(record)
    require(not problems and result["class"] == "pass", (result, problems))
    meta = header("boot", bytes.fromhex(record["seed"]), profile=profile,
                  stop=record["stop"])
    events = [[ts, "o", bytes.fromhex(data).decode("ascii")]
              for channel, ts, data in record["events"] if channel == "serial"]
    save(path, meta, events)


def drive(reader, writer, banner=""):
    start = time.monotonic()
    events = []
    size = 0
    decoder = codecs.getincrementaldecoder("utf8")()

    def pump(delay=None):
        nonlocal size
        deadline = time.monotonic() + (10 if delay is None else delay)
        output = ""
        while True:
            left = deadline - time.monotonic()
            if left <= 0 or not select.select([reader], [], [], left)[0]:
                require(delay is not None, f"prompt timeout, tail {output[-120:]!r}")
                return
            chunk = os.read(reader, 4096)
            require(chunk, f"early console EOF, tail {output[-120:]!r}")
            size += len(chunk)
            require(size <= LIMIT and len(events) < 8192, "console overflow")
            data = decoder.decode(chunk)
            events.append([round(time.monotonic() - start, 6), "o", data])
            output += data
            if delay is None and output.endswith(PROMPT):
                return output

    first = pump()
    if banner:
        require(first == banner + PROMPT, "missing or stale guest challenge")
    for step in STEPS:
        pump(step["after_ms"] / 1000)
        data = keys(step)
        require(os.write(writer, data.encode()) == len(data), "short input write")
        events.append([round(time.monotonic() - start, 6), "i", data])
        if step.get("wait_prompt", True):
            pump()
    pump(0.1)
    decoder.decode(b"", final=True)
    return events


def local(work, shell):
    for name in ("alpha", "beta"):
        (work / name).touch()
    argv = (["bash", "--noprofile", "--norc", "--noediting", "-i"]
            if shell == "bash" else ["zsh", "-df", "+o", "zle", "+o", "promptsp", "+o", "promptcr", "-i"])
    executable = shutil.which(shell)
    require(executable, f"missing {shell}")
    pid, master = pty.fork()
    if not pid:
        try:
            import fcntl
            import struct
            import termios
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
            os.chdir(work)
            os.execve(executable, argv, dict(PATH="/usr/bin:/bin", HOME=str(work),
                       LC_ALL="C", TERM="dumb", PS1=PROMPT, PROMPT_EOL_MARK=""))
        finally:
            os._exit(127)
    try:
        return drive(master, master)
    finally:
        os.close(master)
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        os.waitpid(pid, 0)


def session(path, shell, elf):
    seed = os.urandom(32)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        if elf is None:
            meta = header("pty", seed, script=DIGEST, shell=shell, os=sys.platform)
            events = local(work, shell)
        else:
            command, profile = t0.qemu_command(elf, ADDR)
            meta = header("serial", seed, script=DIGEST, profile=profile)
            challenge = work / "challenge"
            challenge.write_bytes(t0.derive_challenge(seed))
            challenge.chmod(0o400)
            args = [s.replace(t0.PLACEHOLDER, str(challenge)) for s in command]
            with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
                try:
                    events = drive(proc.stdout.fileno(), proc.stdin.fileno(),
                                   meta["i05"]["challenge"] + "\n")
                finally:
                    proc.kill()
    save(path, meta, events)


def read_cast(path):
    with path.open("rb") as src:
        raw = src.read(8 * LIMIT + 1)
    require(len(raw) <= 8 * LIMIT, "cast overflow")
    rows = raw.decode().split("\n")
    head = json.loads(rows[0])
    meta = head["i05"]
    require(head["version"] == 2 and meta["v"] == 0, "bad version")
    seed = bytes.fromhex(meta["seed"])
    challenge = meta["challenge"]
    require(len(seed) == 32 and t0.derive_challenge(seed).hex() == challenge,
            "challenge mismatch")
    inputs, groups = [], [bytearray()]
    last = 0
    for row in rows[1:]:
        if not row:
            continue
        ts, channel, data = json.loads(row)
        require(math.isfinite(ts) and ts >= last, "invalid time")
        last = ts
        if channel == "i":
            inputs.append(data)
            groups.append(bytearray())
        else:
            require(channel == "o", "unknown event")
            groups[-1].extend(data.encode())
    kind = meta["kind"]
    if kind == "boot":
        require(not inputs, "unexpected boot input")
        judge = t0.Judge(bytes.fromhex(challenge), t0.G1_SUCCESS)
        result = judge.feed("serial", bytes(groups[0])) or judge.finish(meta["stop"])
        require(result["class"] == "pass", result)
    else:
        require(kind in ("pty", "serial") and meta["script"] == DIGEST, "wrong script")
        require(inputs == list(map(keys, STEPS)), "input mismatch")
        if kind == "serial":
            banner = (challenge + "\n").encode()
            require(groups[0].startswith(banner), "stale guest challenge")
            del groups[0][:len(banner)]
        for group, step in zip(groups, [{}] + STEPS):
            if step.get("wait_prompt", True):
                require(group.endswith(PROMPT.encode()), "missing prompt")
    return kind, challenge, [bytes(g).replace(b"\r\n", b"\n") for g in groups]


def admit(path, ledger):
    kind, challenge, groups = read_cast(path)
    ledger.mkdir(parents=True, exist_ok=True)
    try:
        (ledger / challenge).touch(exist_ok=False)
    except FileExistsError:
        raise ValueError("stale challenge") from None
    print("accepted", kind, challenge)


def compare(reference, actual):
    a, ca, expected = read_cast(reference)
    b, cb, observed = read_cast(actual)
    require("boot" not in (a, b), "boot is not a shell session")
    require(ca != cb, "stale challenge")
    for i, (left, right) in enumerate(zip(expected, observed, strict=True)):
        if left != right:
            n = next((j for j, pair in enumerate(zip(left, right)) if pair[0] != pair[1]),
                     min(len(left), len(right)))
            raise ValueError(f"step {i} byte {n}: expected {left[n:n+32]!r}, got {right[n:n+32]!r}")
    print("exact match")


def main():
    parser = argparse.ArgumentParser()
    modes = parser.add_subparsers(required=True)
    for name in ("boot", "serial", "pty", "admit", "compare"):
        cmd = modes.add_parser(name)
        cmd.set_defaults(mode=name)
        if name in ("boot", "serial"):
            cmd.add_argument("elf", type=Path)
        if name == "pty":
            cmd.add_argument("--shell", choices=["bash", "zsh"], default="bash")
        if name == "compare":
            cmd.add_argument("reference", type=Path)
        if name == "admit":
            cmd.add_argument("ledger", type=Path)
        cmd.add_argument("path", type=Path)
    args = parser.parse_args()
    if args.mode == "boot":
        boot(args.elf, args.path)
    elif args.mode == "admit":
        admit(args.path, args.ledger)
    elif args.mode == "compare":
        compare(args.reference, args.path)
    else:
        session(args.path, getattr(args, "shell", None), getattr(args, "elf", None))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, TypeError, t0.HarnessError) as error:
        sys.exit(f"I05 failure: {error}")
