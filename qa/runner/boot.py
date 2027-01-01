"""Run one trusted Tirol boot probe on Linux. This is not the G1 guest protocol."""
import argparse
import math
import os
from pathlib import Path
import selectors
import subprocess
import sys
import time


class BootError(Exception):
    pass


def observe(command, records, timeout):
    """Accept only the complete ordered boot prefix through its terminal record."""
    if not math.isfinite(timeout) or timeout <= 0:
        raise ValueError("timeout must be finite and positive")
    deadline = time.monotonic() + timeout
    logs = {"serial": bytearray(), "stderr": bytearray()}
    with subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, bufsize=0) as proc:
        try:
            with selectors.DefaultSelector() as poll:
                poll.register(proc.stdout, selectors.EVENT_READ, "serial")
                poll.register(proc.stderr, selectors.EVENT_READ, "stderr")
                while True:
                    left = deadline - time.monotonic()
                    if left <= 0:
                        raise BootError("boot timed out")
                    if not poll.get_map():
                        raise BootError("QEMU closed before terminal record")
                    for key, _ in poll.select(left):
                        data = os.read(key.fd, 4096)
                        if not data:
                            poll.unregister(key.fileobj)
                            continue
                        buf = logs[key.data]
                        buf.extend(data)
                        if len(buf) > 4096:
                            raise BootError(f"{key.data} exceeded 4096 bytes")
                        if key.data != "serial":
                            continue
                        lines = buf.split(b"\n")
                        done = [line.removesuffix(b"\r").decode("ascii") for line in lines[:-1]]
                        if done != records[:len(done)]:
                            raise BootError("unexpected serial record")
                        if done == records:
                            if lines[-1]:
                                raise BootError("extra serial bytes")
                            return "\n".join(done)
        except (BootError, UnicodeError) as exc:
            raise BootError(f"{exc} | serial {bytes(logs['serial'][:512])!r} "
                            f"| stderr {bytes(logs['stderr'][:512])!r}") from exc
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=1)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def run_boot(elf, ram=512, terminal="TIROL READY", timeout=10, *, reject_granule=False):
    if not Path(elf).is_file():
        raise BootError(f"missing kernel ELF {elf}")
    machine = os.environ.get("TIROL_MACHINE", "virt-8.2")
    cpu = "cortex-a53" if reject_granule else "max"
    command = [
        os.environ.get("QEMU", "qemu-system-aarch64"),
        "-machine", machine + ",gic-version=3,virtualization=off,secure=off",
        "-accel", "tcg", "-cpu", cpu, "-smp", "1", "-m", f"{ram}M",
        "-display", "none", "-monitor", "none", "-serial", "stdio",
        "-nic", "none", "-no-reboot", "-kernel", str(elf),
    ]
    records = ["TIROL BOOT", "TIROL EL 1", f"TIROL RAM_MIB {ram}"]
    records += ["TIROL FAIL GRANULE"] if reject_granule else ["TIROL GRANULE_KIB 16", terminal]
    return observe(command, records, timeout)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("--ram", type=int, default=512, help="RAM in MiB")
    parser.add_argument("--timeout", type=float, default=10)
    control = parser.add_mutually_exclusive_group()
    control.add_argument("--expect-panic", action="store_true")
    control.add_argument("--reject-granule", action="store_true",
                         help="require the emulated Cortex-A53 to fail the 16 KiB check")
    args = parser.parse_args()
    try:
        end = "TIROL PANIC" if args.expect_panic else "TIROL READY"
        print(run_boot(args.elf, args.ram, end, args.timeout, reject_granule=args.reject_granule))
    except (BootError, OSError, ValueError) as error:
        sys.exit(f"Boot probe failed: {error}")
