# SPDX-License-Identifier: Apache-2.0
import json
import math
import socket
import subprocess


def model(alt):
    rows = [bytearray(336 * 3) for _ in range(224)]

    def rect(x, y, w, h, c):
        x1, x2 = max(0, x), min(336, x + w)
        if x2 <= x1:
            return
        for row in rows[y : y + h]:
            row[3 * x1 : 3 * x2] = bytes.fromhex(c) * (x2 - x1)

    for y1, y2, rgb in [
        (0, 28, "1b2150"),
        (28, 46, "343067"),
        (46, 62, "60417c"),
        (62, 78, "a45583"),
        (78, 96, "df7782"),
        (96, 114, "ffad7a"),
        (114, 146, "ffcf91"),
        (146, 153, "98618a"),
        (153, 162, "634f80"),
        (162, 174, "434477"),
        (174, 188, "323e70"),
        (188, 224, "233965"),
    ]:
        rect(0, y1, 336, y2 - y1, rgb)
    for x, y in [(25, 20), (86, 35), (199, 22), (303, 41), (150, 55)]:
        rect(x - 1, y, 3, 1, "ffe7ae")
        rect(x, y - 2, 1, 5, "ffe7ae")
    for i in range(38):
        rect((109 * i + 41) % 330, (7 * i * i + 13) % 58 + 3, 1, 1, "ffeacc")
    sun = "91edff" if alt else "ffedaa"
    for y in range(59, 111):
        r = math.ceil(math.sqrt(676 - (y - 85) ** 2))
        rect(224 - r, y, 1 + 2 * r, 1, sun)
    for x, t, l, r in [
        (167, 84, "684675", "c07685"),
        (283, 74, "543d6e", "92608a"),
        (100, 54, "302c60", "81517a"),
        (36, 88, "24264f", "624375"),
        (325, 91, "24264f", "624375"),
    ]:
        for w in range(148 - t):
            b = w // 6 % 3 - w // 4
            rect(x - w, t + w, 2 * w + 1, 1, l)
            rect(x + b, t + w, w - b + 1, 1, r)
    rect(0, 146, 336, 2, "98618a")
    for i in range(55):
        rect(
            (79 * i + 8) % 316, 149 + (3 * i * i + 2 * i) % 73, 6 + i % 16, 1, "775885"
        )
    for i in range(14):
        rect(200 + i + (13 * i) % 11, 146 + i * 4, 39 - 2 * i, 2, sun)

    def tree(x, y, h):
        rect(x - 1, y - h, 3, h, "111c3b")
        for r in range(1, h - 5, 2):
            w = r // 6 + (r % (h // 5)) // 3
            rect(x - w, y - h + r, 2 * w + 1, 2, "111c3b")

    for i in range(18):
        tree(i * 8, 147, 17 + i * 23 % 29)
        tree(336 - i * 5, 147, 17 + i * 37 % 21)
    for i in range(90):
        rect(i * 2, 166 + i * 2 // 3, 2, 60, "111c3b")
        rect(334 - i * 2, 180 + i, 2, 44, "111c3b")
    for t in [
        (12, 192, 103),
        (43, 195, 72),
        (72, 212, 48),
        (290, 217, 68),
        (320, 209, 111),
    ]:
        tree(*t)
    bg = bytes.fromhex("1d2b36")
    return (
        bg * 800 * 48
        + b"".join(
            (
                bg * 64
                + b"".join(row[i : i + 3] * 2 for i in range(0, 1008, 3))
                + bg * 64
            )
            * 2
            for row in rows
        )
        + bg * 800 * 104
    )


def fnv(raw):
    data = bytearray(b"\xff" * 1920000)
    for c in range(3):
        data[c::4] = raw[2 - c :: 3]
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def scanout(dest, kernel, *, key=None):
    """Keep the display alive after PSCI shutdown, then read it via QMP."""
    serial = dest / "ramfb.log"
    ppm = dest / "screen.ppm"
    cmd = [
        "qemu-system-aarch64",
        "-accel",
        "tcg",
        "-M",
        "virt",
        "-cpu",
        "max",
        "-m",
        "512",
        "-display",
        "none",
        "-device",
        "ramfb",
        "-nic",
        "none",
        "-S",
        "-no-shutdown",
        "-no-reboot",
        "-monitor",
        "none",
        "-qmp",
        "stdio",
        "-serial",
        f"file:{serial}",
        "-kernel",
        str(kernel),
    ]
    for name, addr in [("launch.bin", 0x47FC0000), ("ram.bin", 0x48000000)]:
        cmd += ["-device", f"loader,file={dest / name},addr={addr:#x},force-raw=on"]
    host, guest = socket.socketpair()
    sender, receiver = socket.socketpair()
    passed = ()
    if key is not None:
        i = cmd.index("-serial")
        passed = (receiver.fileno(),)
        cmd[i : i + 2] = [
            "-chardev",
            f"socket,id=uart,fd={passed[0]},logfile={serial}",
            "-serial",
            "chardev:uart",
        ]
    with (
        host,
        guest,
        sender,
        receiver,
        subprocess.Popen(cmd, stdin=guest, stdout=guest, pass_fds=passed) as proc,
    ):
        try:
            guest.close()
            receiver.close()
            host.settimeout(30)
            with host.makefile("rb") as events:
                if "QMP" not in json.loads(events.readline()):
                    raise RuntimeError("missing QMP greeting")
                host.sendall(b'{"execute":"qmp_capabilities"}\n')
                if "return" not in json.loads(events.readline()):
                    raise RuntimeError("QMP negotiation failed")
                host.sendall(b'{"execute":"cont"}\n')
                if key is not None:
                    sender.settimeout(20)
                    output = bytearray()
                    while b"key ready\n" not in output:
                        chunk = sender.recv(4096)
                        if not chunk or len(output) > 65536:
                            raise ValueError("window did not request input")
                        output.extend(chunk)
                    sender.sendall(key)
                    # QEMU may block on per-byte UART writes before PSCI shutdown.
                    while b"key done\n" not in output:
                        chunk = sender.recv(4096)
                        if not chunk or len(output) > 65536:
                            raise ValueError("serial output did not finish")
                        output.extend(chunk)
                while True:
                    event = json.loads(events.readline())
                    if "error" in event:
                        raise RuntimeError(event)
                    if event.get("event") == "SHUTDOWN":
                        break
                command = {
                    "execute": "screendump",
                    "arguments": {"filename": str(ppm)},
                    "id": 1,
                }
                host.sendall(json.dumps(command).encode() + b"\n")
                while True:
                    result = json.loads(events.readline())
                    if result.get("id") == 1:
                        if "return" not in result:
                            raise RuntimeError(result)
                        break
        finally:
            proc.kill()
