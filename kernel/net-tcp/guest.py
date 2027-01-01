"""Two loopback ports held for the entire run. Only one listens."""
import os
import socket
import subprocess
import threading

target = "aarch64-unknown-none-softfloat"
payload = b"Tirol\0K06-1\xff!"


def bind():
    sock = socket.socket()
    sock.bind(("127.0.0.1", 0))
    return sock


received = bytearray()


def echo():
    with server.accept()[0] as conn:
        conn.settimeout(12)
        while data := conn.recv(4096):
            received.extend(data)
            conn.sendall(data)
        conn.shutdown(socket.SHUT_WR)
        received.append(0)  # witness EOF


with bind() as server, bind() as closed:
    server.listen(1)
    env = dict(os.environ, ECHO_PORT=str(server.getsockname()[1]),
               CLOSED_PORT=str(closed.getsockname()[1]))
    subprocess.run(["cargo", "rustc", "--release", "--locked", "--offline",
                    "--features", "guest", "--bin", "echo", "--target", target,
                    "--", "-C", "link-arg=-Tbuild/kernel/net/qemu/link.ld"],
                   env=env, check=True)
    worker = threading.Thread(target=echo, daemon=True)
    worker.start()
    elf = os.path.join(os.environ.get("CARGO_TARGET_DIR", "target"), target, "release/echo")
    run = subprocess.run(["qemu-system-aarch64", "-M", "virt-8.2", "-accel", "tcg",
                          "-cpu", "max", "-smp", "1", "-m", "512M", "-nodefaults",
                          "-display", "none", "-serial", "stdio", "-monitor", "none",
                          "-global", "virtio-mmio.force-legacy=false",
                          "-netdev", "user,id=local,ipv6=off",
                          "-device", "virtio-net-device,netdev=local",
                          "-kernel", elf], capture_output=True, timeout=20, text=True)
    print(run.stderr, run.stdout, sep="", end="")
    run.check_returncode()
    worker.join(1)
    if (worker.is_alive() or received != payload + b"\0" or
            run.stdout.splitlines() != [f"K06-1 echo {len(payload)} TIME_WAIT",
                                        "K06-1 ECONNREFUSED 61", "K06-1 PASS"]):
        raise SystemExit("guest or host stream/EOF mismatch")
    print("host verified", payload.hex(), "EOF")
