"""E07 screen tap: run QEMU, pass its serial through unchanged, take QMP screendumps at checkpoints.

Usage: tap.py --qmp SOCK --dir DIR --at PREFIX [--at PREFIX ...] -- qemu-system-aarch64 ...

The tap sits between the A08 runner and QEMU. Serial (QEMU stdout) is forwarded byte for byte
to the tap's stdout, so the A08 judge sees exactly what the guest wrote. When a complete serial
line starts with a checkpoint prefix, the tap pauses the VM, writes `DIR/screen-<n>.ppm`, resumes
it and only then forwards the line. It then reports the dump on stderr as one whole line:

    E07 SCREEN <n> <serial_offset> <width>x<height> <pixel_sha256>

serial_offset is the number of serial bytes forwarded before the checkpoint line. The A08 runner
records stderr in its event list (never parsed as records), so the dump's hash is inside the run
record and covered by the record's own hash. QEMU's stderr is forwarded line by line, so a note
never lands in the middle of another line. The guest cannot write to stderr.

Standard library only; runs with `python3 -I`.
"""
import hashlib
import json
import os
import selectors
import signal
import socket
import subprocess
import sys
import time


def parse_ppm(data):
    """Binary P6, maxval 255. Returns (width, height, rgb bytes)."""
    fields, pos = [], 0
    while len(fields) < 4:
        while data[pos:pos + 1].isspace():
            pos += 1
        if data[pos:pos + 1] == b"#":
            pos = data.index(b"\n", pos) + 1
            continue
        end = pos
        while not data[end:end + 1].isspace():
            end += 1
        fields.append(data[pos:end])
        pos = end
    magic, w, h, maxval = fields[0], int(fields[1]), int(fields[2]), int(fields[3])
    if magic != b"P6" or maxval != 255:
        raise ValueError("not a P6/255 PPM")
    rgb = data[pos + 1:pos + 1 + w * h * 3]
    if len(rgb) != w * h * 3:
        raise ValueError("truncated PPM")
    return w, h, rgb


def pixel_sha256(w, h, rgb):
    return hashlib.sha256(f"tirol-e07-rgb8 {w}x{h}\n".encode() + rgb).hexdigest()


class Qmp:
    def __init__(self, path, deadline):
        while True:
            try:
                self.sock = socket.socket(socket.AF_UNIX)
                self.sock.connect(path)
                break
            except OSError:
                self.sock.close()
                if time.monotonic() > deadline:
                    raise
                time.sleep(0.02)
        self.f = self.sock.makefile("rw")
        self.f.readline()  # greeting
        self.call("qmp_capabilities")

    def call(self, command, **arguments):
        msg = {"execute": command}
        if arguments:
            msg["arguments"] = arguments
        self.f.write(json.dumps(msg) + "\n")
        self.f.flush()
        while True:
            reply = json.loads(self.f.readline())
            if "return" in reply:
                return reply["return"]
            if "error" in reply:
                raise RuntimeError(f"QMP {command}: {reply['error']}")
            # asynchronous events (STOP, RESUME, ...) are skipped


def main(argv):
    args = {"--at": []}
    i = 0
    while argv[i] != "--":
        if argv[i] == "--at":
            args["--at"].append(argv[i + 1].encode())
        else:
            args[argv[i]] = argv[i + 1]
        i += 2
    command = argv[i + 1:]
    sock, out_dir, prefixes = args["--qmp"], args["--dir"], args["--at"]
    proc = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, bufsize=0)

    def stop(signum, _frame):  # the A08 runner stops the tap; QEMU must not outlive it
        proc.kill()
        proc.wait()
        os._exit(128 + signum)

    signal.signal(signal.SIGTERM, stop)
    state = {"qmp": None, "offset": 0, "count": 0, "buf": b"", "mid": False}

    def forward(part):
        os.write(1, part)
        state["offset"] += len(part)

    def checkpoint():
        state["count"] += 1
        n = state["count"]
        state["qmp"] = state["qmp"] or Qmp(sock, time.monotonic() + 10)
        qmp = state["qmp"]
        path = os.path.abspath(os.path.join(out_dir, f"screen-{n}.ppm"))
        qmp.call("stop")
        qmp.call("screendump", filename=path)
        qmp.call("cont")
        with open(path, "rb") as f:
            w, h, rgb = parse_ppm(f.read())
        os.write(2, f"E07 SCREEN {n} {state['offset']} {w}x{h} {pixel_sha256(w, h, rgb)}\n".encode())

    def feed(data):
        buf = state["buf"] + data
        while buf:
            nl = buf.find(b"\n")
            if state["mid"]:  # rest of a line already partly forwarded: never a checkpoint
                part = buf if nl < 0 else buf[:nl + 1]
                forward(part)
                buf, state["mid"] = buf[len(part):], nl < 0
            elif nl >= 0:
                raw, buf = buf[:nl + 1], buf[nl + 1:]
                if any(raw.startswith(p) for p in prefixes):
                    checkpoint()
                forward(raw)
            elif len(buf) < 4096 and any(buf[:len(p)] == p[:len(buf)] for p in prefixes):
                break  # may still become a checkpoint line: hold until its newline
            else:
                forward(buf)
                buf, state["mid"] = b"", True
        state["buf"] = buf

    errline = b""
    with selectors.DefaultSelector() as poll:
        poll.register(proc.stdout, selectors.EVENT_READ, "serial")
        poll.register(proc.stderr, selectors.EVENT_READ, "stderr")
        while poll.get_map():
            for key, _ in poll.select():
                data = os.read(key.fd, 4096)
                if key.data == "serial":
                    if data:
                        feed(data)
                    else:
                        poll.unregister(key.fileobj)
                        if state["buf"]:
                            forward(state["buf"])
                    continue
                if not data:
                    poll.unregister(key.fileobj)
                    if errline:
                        os.write(2, errline + b"\n")
                    continue
                errline += data
                *whole, errline = errline.split(b"\n")
                for w in whole:
                    os.write(2, w + b"\n")
    return proc.wait()


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except KeyboardInterrupt:
        sys.exit(130)
