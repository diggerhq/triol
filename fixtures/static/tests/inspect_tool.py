"""Independent inspection of A04 fixtures.

Nothing here reads pack.py. Load commands come from LLVM's Mach-O reader
(`llvm-objdump --macho --private-headers`), instructions from GNU objdump run on
the raw file bytes (`-b binary -m aarch64`). Both are external tools.
"""
import os
import re
import subprocess

GNU_OBJDUMP = os.environ.get("GNU_OBJDUMP", "aarch64-unknown-linux-gnu-objdump")
LLVM_OBJDUMP = os.environ.get("LLVM_OBJDUMP", "llvm-objdump")

DYNAMIC = {"LC_LOAD_DYLINKER", "LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB",
           "LC_LAZY_LOAD_DYLIB", "LC_DYLD_INFO", "LC_DYLD_INFO_ONLY", "LC_DYLD_CHAINED_FIXUPS",
           "LC_DYLD_EXPORTS_TRIE", "LC_MAIN", "LC_DYSYMTAB", "LC_SYMTAB", "LC_RPATH",
           "LC_CODE_SIGNATURE", "LC_ID_DYLINKER", "LC_DYLD_ENVIRONMENT"}
# Instructions a fixture must never contain: privileged, system-register, or
# another trap flavor. svc is allowed only as svc #0x80.
FORBIDDEN = re.compile(r"^(hvc|smc|eret|msr|mrs|sys|sysl|brk|hlt|dcps\d|ldr\s+\S+,\s*0x)")


class InspectError(Exception):
    pass


def _run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode or "error" in r.stderr.lower():
        raise InspectError(f"{cmd[0]} rejected the file: {r.stderr.strip()[:200]}")
    return r.stdout


def load_commands(path):
    """Parse llvm-objdump's report into a header dict and a list of commands."""
    text = _run([LLVM_OBJDUMP, "--macho", "--private-headers", path])
    lines = text.splitlines()
    header = None
    for i, line in enumerate(lines):
        if line.strip().startswith("magic cputype"):
            f = lines[i + 1].split()
            header = {"magic": f[0], "cputype": f[1], "cpusubtype": f[2], "filetype": f[4],
                      "ncmds": int(f[5]), "sizeofcmds": int(f[6]), "flags": f[7:]}
            break
    if header is None:
        raise InspectError("no Mach-O header in llvm-objdump output")
    cmds, cur = [], None
    for line in lines:
        s = line.strip()
        if s.startswith("Load command"):
            cur = {}
            cmds.append(cur)
        elif cur is not None and s:
            m = re.match(r"^(cmd|cmdsize|segname|vmaddr|vmsize|fileoff|filesize|maxprot|initprot|"
                         r"nsects|flags|flavor|count)\s+(.*)$", s)
            if m:
                cur[m.group(1)] = m.group(2).strip()
            for reg, val in re.findall(r"\b(x\d+|fp|lr|sp|pc|cpsr)\s+(0x[0-9a-f]+)", s):
                cur.setdefault("regs", {})[reg] = int(val, 16)
    return header, cmds, text


def disassemble(path, start, stop):
    text = _run([GNU_OBJDUMP, "-D", "-b", "binary", "-m", "aarch64",
                 f"--start-address={start:#x}", f"--stop-address={stop:#x}", path])
    insns = []
    for line in text.splitlines():
        m = re.match(r"^\s*([0-9a-f]+):\s+([0-9a-f]{8})\s+(.*)$", line)
        if m:
            insns.append((int(m.group(1), 16), int(m.group(2), 16), m.group(3).split("//")[0].strip()))
    return insns, text


def inspect(path):
    """Return a report dict, or raise InspectError if the file breaks the A04 profile."""
    size = os.path.getsize(path)
    header, cmds, report = load_commands(path)
    want = {"magic": "MH_MAGIC_64", "cputype": "ARM64", "cpusubtype": "ALL", "filetype": "EXECUTE"}
    for k, v in want.items():
        if header[k] != v:
            raise InspectError(f"header {k}={header[k]}, want {v}")
    if header["flags"] != ["NOUNDEFS"]:
        raise InspectError(f"header flags {header['flags']}")
    if header["ncmds"] != len(cmds):
        raise InspectError("ncmds does not match the commands llvm-objdump found")
    names = [c.get("cmd") for c in cmds]
    bad = sorted(set(names) & DYNAMIC)
    if bad:
        raise InspectError(f"dynamic or unexpected commands: {bad}")
    if sorted(names) != ["LC_SEGMENT_64", "LC_UNIXTHREAD"]:
        raise InspectError(f"commands {names}, want one LC_SEGMENT_64 and one LC_UNIXTHREAD")
    seg = cmds[names.index("LC_SEGMENT_64")]
    thr = cmds[names.index("LC_UNIXTHREAD")]
    if thr.get("flavor") != "ARM_THREAD_STATE64" or thr.get("count") != "ARM_THREAD_STATE64_COUNT":
        raise InspectError(f"thread flavor/count {thr.get('flavor')}/{thr.get('count')}")
    regs = thr.get("regs", {})
    if len(regs) != 34:
        raise InspectError(f"thread state has {len(regs)} registers")
    nonzero = sorted(r for r, v in regs.items() if v and r != "pc")
    if nonzero:
        raise InspectError(f"thread state sets {nonzero}; only pc is allowed")
    vmaddr, vmsize = int(seg["vmaddr"], 16), int(seg["vmsize"], 16)
    fileoff, filesize = int(seg["fileoff"]), int(seg["filesize"])
    if seg["maxprot"] != "r-x" or seg["initprot"] != "r-x" or seg["nsects"] != "0":
        raise InspectError(f"segment prot/sections {seg['maxprot']} {seg['initprot']} {seg['nsects']}")
    if fileoff != 0 or filesize != size or filesize > vmsize or vmsize % 0x4000 or vmaddr % 0x4000:
        raise InspectError("segment does not map the whole file in 16 KiB pages")
    pc = regs["pc"]
    code_off = pc - vmaddr
    if not (32 + header["sizeofcmds"] <= code_off < filesize) or code_off % 4:
        raise InspectError(f"pc {pc:#x} not in code after the load commands")
    insns, listing = disassemble(path, code_off, filesize)
    if len(insns) * 4 != filesize - code_off:
        raise InspectError("disassembly does not cover the code")
    selectors = set()
    for i, (off, word, asm) in enumerate(insns):
        if asm.startswith("svc") and asm != "svc\t#0x80":
            raise InspectError(f"{off:#x}: {asm}")
        if FORBIDDEN.match(asm) or asm.startswith("adrp"):
            raise InspectError(f"{off:#x}: forbidden instruction {asm}")
        m = re.match(r"^(b|b\.\w+|bl|cbz|cbnz|tbz|tbnz)\s.*?0x([0-9a-f]+)", asm)
        if m and not code_off <= int(m.group(2), 16) < filesize:
            raise InspectError(f"{off:#x}: branch leaves the code")
        if asm == "svc\t#0x80":
            prior = [a for _, _, a in insns[:i] if a.startswith("mov\tx16,")]
            selectors.add(int(prior[-1].split("#")[-1], 0) if prior else None)
    return {"header": header, "segment": seg, "pc": pc, "code_offset": code_off,
            "instructions": len(insns), "selectors": sorted(selectors, key=str),
            "vmaddr": vmaddr, "vmsize": vmsize, "filesize": filesize,
            "load_commands": report, "disassembly": listing}


if __name__ == "__main__":
    import sys
    for p in sys.argv[1:]:
        r = inspect(p)
        print(r["load_commands"])
        print(r["disassembly"])
        print(f"OK {p}: pc={r['pc']:#x} code_offset={r['code_offset']:#x} "
              f"instructions={r['instructions']} selectors={r['selectors']}")
