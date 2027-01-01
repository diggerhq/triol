"""Translate tstart's mapped frames into the L06 flat test machine."""
from pathlib import Path
import re
import struct
import subprocess

PAGE = 16384
KERNEL = "target/aarch64-unknown-none-softfloat/debug/tirol-l06-qemu"


def run(folder, seeds):
    desc = (folder / "launch.bin").read_bytes()
    ram = (folder / "ram.bin").read_bytes()
    magic, pc, sp, x0, spsr, pages = struct.unpack_from("<6Q", desc)
    base, size = struct.unpack_from("<2Q", desc, 12 * 8)
    if (magic != int.from_bytes(b"TLAUNCH0", "little") or spsr or
            len(desc) != 128 + 24 * pages or len(ram) != size):
        raise ValueError("invalid C05 descriptor")
    cmd = ["qemu-system-aarch64", "-M", "virt-8.2", "-cpu", "max", "-accel", "tcg",
           "-smp", "1", "-m", "512M", "-nographic", "-monitor", "none",
           "-serial", "stdio", "-nic", "none", "-no-reboot", "-kernel", KERNEL]

    def load(name, addr, data):
        path = folder / name
        path.write_bytes(data)
        cmd.extend(["-device", f"loader,file={path},addr={addr:#x},force-raw=on"])

    writable = []
    previous = 0
    for va, pa, perm in struct.iter_unpack("<3Q", desc[128:]):
        if not (0x45000000 <= va < 0x50000000 and previous < va and
                base <= pa <= base + size - PAGE and not (va | pa) % PAGE):
            raise ValueError("bad C05 page")
        previous = va
        load(f"{va:x}.bin", va, ram[pa-base:pa-base+PAGE])
        if perm & 2:
            if writable and writable[-1][0] + writable[-1][1] == va:
                writable[-1][1] += PAGE
            else:
                writable.append([va, PAGE])
    if len(writable) > 6:
        raise ValueError("too many snapshot ranges")
    header = struct.pack("<8s5Q", b"L065V000", pc, sp, x0, seeds, len(writable))
    for va, length in writable:
        header += struct.pack("<3Q", va, length, length)
    load("header.bin", 0x44000000, header.ljust(192, b"\0"))
    with (folder / "serial.log").open("wb") as log:
        subprocess.run(cmd, stdout=log, timeout=120, check=True)


def grade(serial, seeds, expected):
    lines = serial.split(b"\n")
    if (len(lines) != 2 * seeds + 3 or lines[0] != f"L06 BEGIN seeds={seeds}".encode()
            or lines[-2:] != [b"L06 END unclean=0", b""]):
        raise ValueError("unexpected, incomplete or unclean serial transcript")
    rates = set()
    for seed in range(seeds):
        data, stats = lines[1 + 2*seed:3 + 2*seed]
        want = f"L06 s={seed} ".encode() + expected
        if data + b"\n" != want:
            raise ValueError(f"expected {want!r}, got {data!r}")
        match = re.fullmatch(
            f"L06 STAT s={seed} ".encode() +
            rb"k=([0-9]+) calls=[1-9][0-9]* switches=[1-9][0-9]* blocks=[0-9]+ "
            rb"mapped_pages=[1-9][0-9]* live_pages=0 bad_unmaps=0 ports=[01] end=0 clean=true",
            stats)
        if not match:
            raise ValueError(f"seed {seed}: {stats!r}")
        rates.add(int(match[1]))
    if seeds > 1 and len(rates) < 2:
        raise ValueError("no preemption rate variation")
    return len(rates)


def main():
    expected = Path(__file__).with_name("expected.txt").read_bytes()
    run(Path("good"), 100)
    rates = grade(Path("good/serial.log").read_bytes(), 100, expected)
    print(f"PASS seeds 0..99, {rates} distinct preemption divisors")
    run(Path("twice"), 1)
    mutant = Path("twice/serial.log").read_bytes()
    # Only the measured count may differ. A crash or timeout is not a kill.
    grade(mutant, 1, expected.replace(b"once=1", b"once=2"))
    try:
        grade(mutant, 1, expected)
    except ValueError as error:
        print(f"PASS rejected double initializer: {error}")
    else:
        raise ValueError("mutant survived")


if __name__ == "__main__":
    main()
