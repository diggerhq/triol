"""Minimal thin arm64 Mach-O reader for R01 checks (original, Apache-2.0):
segments, sections, exported-symbol addresses (via llvm-nm), vmaddr -> file
offset."""
import shutil, struct, subprocess

LC_SEGMENT_64 = 0x19

class MachO:
    def __init__(self, path):
        self.path = path
        self.data = bytearray(open(path, "rb").read())
        magic, cpu, _sub, self.filetype, ncmds, _size, _flags, _res = struct.unpack_from("<8I", self.data, 0)
        if magic != 0xFEEDFACF or cpu != 0x0100000C:
            raise ValueError(f"{path}: not a thin arm64 Mach-O")
        self.segments, self.sections, off = [], [], 32
        for _ in range(ncmds):
            cmd, size = struct.unpack_from("<2I", self.data, off)
            if cmd == LC_SEGMENT_64:
                name = self.data[off + 8:off + 24].rstrip(b"\0").decode()
                vmaddr, vmsize, fileoff, filesize = struct.unpack_from("<4Q", self.data, off + 24)
                nsects = struct.unpack_from("<I", self.data, off + 64)[0]
                self.segments.append((name, vmaddr, vmsize, fileoff, filesize))
                for i in range(nsects):
                    s = off + 72 + 80 * i
                    sect = self.data[s:s + 16].rstrip(b"\0").decode()
                    addr, ssize = struct.unpack_from("<2Q", self.data, s + 32)
                    self.sections.append((name, sect, addr, ssize))
            off += size

    def fileoff(self, addr, n=1):
        for _name, vmaddr, _vmsize, fileoff, filesize in self.segments:
            if vmaddr <= addr and addr + n <= vmaddr + filesize:
                return fileoff + (addr - vmaddr)
        return None  # zero-fill (bss) or unmapped

    def read(self, addr, n):
        off = self.fileoff(addr, n)
        return bytes(n) if off is None else bytes(self.data[off:off + n])

    def symbol(self, name):
        tool = shutil.which("llvm-nm") or "nm"
        for line in subprocess.run([tool, "-gU", self.path], check=True, text=True,
                                   capture_output=True).stdout.splitlines():
            parts = line.split()
            if len(parts) == 3 and parts[2] == name:
                return int(parts[0], 16)
        raise KeyError(f"{self.path}: no exported {name}")
