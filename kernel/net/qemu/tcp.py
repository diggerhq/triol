"""Local SLIRP peer. Reserve the unused port throughout the guest run."""
import hashlib
import os
import socket
import struct
import subprocess
import threading
from pathlib import Path


def bind():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    return s


received = bytearray()
events = []


def echo_peer():
    with echo.accept()[0] as conn:
        conn.settimeout(12)
        while data := conn.recv(4096):
            received.extend(data)
            conn.sendall(data)
        conn.shutdown(socket.SHUT_WR)
        events.append("EOF")


def reset_peer():
    with reset.accept()[0] as conn:
        conn.settimeout(12)
        if conn.recv(5, socket.MSG_WAITALL) == b"reset":
            conn.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            events.append("RST")


target = "aarch64-unknown-none-softfloat"
with bind() as echo, bind() as reset, bind() as closed:
    echo.listen(1)
    reset.listen(1)
    env = dict(os.environ)
    for key, sock in (("ECHO", echo), ("RESET", reset), ("CLOSED", closed)):
        env[key + "_PORT"] = str(sock.getsockname()[1])
    subprocess.run(["cargo", "build", "--offline", "--locked", "--release",
                    "--target", target, "--features", "tcp"], env=env, check=True)
    elf = Path(env.get("CARGO_TARGET_DIR", "target")) / target / "release/tirol-net-qemu"
    print("ELF", hashlib.sha256(elf.read_bytes()).hexdigest())
    for peer in echo_peer, reset_peer:
        threading.Thread(target=peer, daemon=True).start()
    run = subprocess.run([
        "qemu-system-aarch64", "-M", "virt-8.2", "-accel", "tcg", "-cpu", "max",
        "-smp", "1", "-m", "512M", "-nodefaults", "-display", "none", "-serial",
        "stdio", "-monitor", "none", "-global", "virtio-mmio.force-legacy=false",
        "-netdev", "user,id=local,ipv6=off",
        "-device", "virtio-net-device,netdev=local,mac=52:54:00:88:00:02",
        "-netdev", "hubport,id=fx,hubid=1",
        "-device", "virtio-net-device,netdev=fx,mac=52:54:00:88:00:01",
        "-kernel", elf], capture_output=True, timeout=36, text=True)
    print(run.stderr, run.stdout, sep="", end="")
    print("host", len(received), hashlib.sha256(received).hexdigest(), events)
    run.check_returncode()
    expected = bytes((i * 7 + i // 251) % 256 for i in range(65536))
    if (received != expected or events != ["EOF", "RST"] or
            run.stdout.splitlines()[1:] != [
                "K06Q CASE echo_65536 PASS 301=Exit(0)",
                "K06Q CASE refused_61 PASS 302=Exit(0)",
                "K06Q CASE reset_54 PASS 303=Exit(0)", "K06Q PASS"]):
        raise SystemExit("TCP guest or host mismatch")
