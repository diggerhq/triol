"""Boot twice with one disposable raw disk. Verify the result independently."""
import os
from pathlib import Path
import secrets
import struct
import subprocess
import sys
import tempfile


def run(*args, cwd=None):
    return subprocess.run(args, check=True, timeout=30, cwd=cwd,
                          stdout=subprocess.PIPE).stdout


def boot(folder, expected, ro=False, disks=1, legacy=False):
    devices = []
    for i in range(disks):
        path = "disk.img" if i == 0 else "other.img"
        devices.extend(["-drive", f"file={path},format=raw,id=d{i},if=none" +
                        (",readonly=on" if ro else ""),
                        "-device", f"virtio-blk-device,drive=d{i}"])
    result = run(os.environ.get("QEMU", "qemu-system-aarch64"),
                 "-machine", "virt,gic-version=3,virtualization=off,secure=off",
                 "-cpu", "max", "-accel", "tcg", "-smp", "1", "-m", "256M",
                 "-display", "none", "-nodefaults", "-nic", "none", "-no-reboot",
                 "-serial", "stdio", "-monitor", "none",
                 "-global", "virtio-mmio.force-legacy=" + ("true" if legacy else "false"),
                 *devices,
                 "-kernel", Path(sys.argv[1]).resolve(), cwd=folder)
    if result != expected + b"\n":
        raise RuntimeError((result, expected))
    print(result.decode().strip())


def check(folder):
    root = folder / "root"
    root.mkdir()
    nonce = secrets.token_hex(8).encode()
    before = b"empty " + nonce
    after = b"hello " + nonce[::-1]
    (root / "test.txt").write_bytes(before)
    (root / "neighbor").write_bytes(b"leave me alone")
    disk = folder / "disk.img"
    run("mke2fs", "-q", "-F", "-t", "ext2", "-O", "none,filetype", "-b", "4096",
        "-I", "256", "-d", root, disk, "2048")
    original = disk.read_bytes()
    if original.count(before) != 1:
        raise RuntimeError("ambiguous input")
    if "--create" in sys.argv:
        data = bytes(nonce[i % 16] ^ (i % 256) ^ (i >> 12) for i in range(32768))
        inode = None
        for change, state, expected in [(b"CREATED ", b"FOUND ", data),
                                        (b"SHRANK ", b"PARTIAL ", data[:4097]),
                                        (b"ALIGNED ", b"ONE ", data[:4096]),
                                        (b"TRUNCATED ", b"EMPTY ", b""),
                                        (b"REGROWN ", b"SHORT ", data[:17]),
                                        (b"EXPANDED ", b"LONG ", data[:-1])]:
            boot(folder, change + nonce)
            image = disk.read_bytes()
            boot(folder, state + nonce, ro=True)
            if disk.read_bytes() != image:
                raise RuntimeError("read-only reboot changed disk")
            current = run("debugfs", "-R", "stat /" + nonce.decode(), disk).split()[1]
            if inode is not None and current != inode:
                raise RuntimeError("inode changed")
            inode = current
            for path, contents in [(nonce.decode(), expected), ("test.txt", before),
                                   ("neighbor", b"leave me alone")]:
                if run("debugfs", "-R", "cat /" + path, disk) != contents:
                    raise RuntimeError("wrong contents for " + path)
            run("e2fsck", "-fn", disk)
        print("PASS creation, truncation, regrowth, neighbors and e2fsck")
        # Corrupt an entry other than the challenge or the file read by
        # name. Only a complete enumeration should encounter these errors.
        start = int(run("debugfs", "-R", "blocks /", disk)) * 4096
        directory = image[start:start+4096]
        base = 4 * 4096 + (int(inode) - 1) * 256
        first = struct.unpack_from("<I", image, base + 40)[0]
        for field, value in [(68, first), (68, start // 4096), (68, 0), (68, 2048),
                             (72, first), (88, first), (4, 32769), (28, 56)]:
            damaged = bytearray(image)
            struct.pack_into("<I", damaged, base + field, value)
            disk.write_bytes(damaged)
            boot(folder, b"BAD INODE")
            if disk.read_bytes() != damaged:
                raise RuntimeError("bad multi-block inode modified")
        neighbor = start + directory.index(b"neighbor") - 8
        lost = start + directory.index(b"lost+found") - 8
        for offset, patch in [(neighbor + 7, b"\x02"), (lost + 6, b"\x08\x02neighbor"),
                              (neighbor + 8, b"/"), (lost + 7, b"\x01"),
                              (start + 7, b"\x01"), (neighbor, struct.pack("<I", 0xffff))]:
            damaged = bytearray(image)
            damaged[offset:offset+len(patch)] = patch
            disk.write_bytes(damaged)
            boot(folder, b"BAD LIST", ro=True)
            if disk.read_bytes() != damaged:
                raise RuntimeError("enumeration changed disk")
        for offset, patch in [(1024 + 58, bytes(2)), (4096 + 12, bytes(2)),
                              (1024 + 16, bytes(4))]:
            damaged = bytearray(original)
            damaged[offset:offset + len(patch)] = patch
            disk.write_bytes(damaged)
            boot(folder, b"BAD LAYOUT")
            if disk.read_bytes() != damaged:
                raise RuntimeError("damaged volume modified")
        return
    other = folder / "other.img"
    other.write_bytes(original)
    for expected, options in [(b"NO DISK", dict(disks=0)),
                              (b"MULTIPLE DISKS", dict(disks=2)),
                              (b"TRANSPORT ERROR", dict(legacy=True))]:
        boot(folder, expected, **options)
        if disk.read_bytes() != original or other.read_bytes() != original:
            raise RuntimeError("rejected transport modified media")
    boot(folder, b"FLUSHED " + after)
    boot(folder, b"READ " + after, ro=True)
    if disk.read_bytes() != original.replace(before, after):
        raise RuntimeError("unexpected sectors changed")
    if run("debugfs", "-R", "cat /test.txt", disk) != after:
        raise RuntimeError("debugfs disagrees")
    run("e2fsck", "-fn", disk)
    print("PASS whole-image comparison, debugfs and e2fsck")

    # Independently locate the directory and file via e2fsprogs for corruption tests.
    root_block = int(run("debugfs", "-R", "blocks /", disk))
    inode = int(run("debugfs", "-R", "stat /test.txt", disk).split()[1])
    pointer = 4 * 4096 + (inode - 1) * 256 + 40
    for offset, patch, error in [
        (1024 + 56, bytes(2), b"BAD LAYOUT"),
        (1024 + 96, struct.pack("<I", 0x42), b"BAD LAYOUT"),
        (root_block * 4096 + 4, bytes(2), b"BAD DIRECTORY"),
        (pointer - 36, bytes(4), b"BAD INODE"),
        (pointer, struct.pack("<I", 4), b"BAD INODE"),
        (pointer, struct.pack("<I", root_block), b"BAD INODE"),
        (pointer, struct.pack("<I", 2048), b"BAD INODE"),
    ]:
        damaged = bytearray(original)
        damaged[offset:offset + len(patch)] = patch
        disk.write_bytes(damaged)
        boot(folder, error)
        if disk.read_bytes() != damaged:
            raise RuntimeError("rejected disk modified")


with tempfile.TemporaryDirectory() as tmp:
    check(Path(tmp))
