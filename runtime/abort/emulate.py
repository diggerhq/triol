"""Local ARM64 instruction check. Only maps the test caller and provider code."""
import json
import re
import struct
import subprocess
import sys
from pathlib import Path

from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_HOOK_INTR
from unicorn.arm64_const import (
    UC_ARM64_REG_PC, UC_ARM64_REG_SP, UC_ARM64_REG_LR, UC_ARM64_REG_NZCV,
    UC_ARM64_REG_X0, UC_ARM64_REG_X1, UC_ARM64_REG_X2, UC_ARM64_REG_X16,
)

out = Path(sys.argv[1])
caller = out / "caller"
provider = out / "libSystem.B.dylib"
vectors = json.loads(Path("vectors.json").read_text())


def address(pattern, *cmd):
    listing = subprocess.check_output(cmd, text=True)
    value, = re.findall(pattern, listing, re.MULTILINE)
    return int(value, 16)


entry = address(r"^([0-9a-f]+) T _main$", "llvm-nm", caller)
slot = address(r"\(__DATA_CONST,__got\) 1 entries\n[^\n]+\n(0x\w+) +\d+ _abort$",
               "llvm-objdump", "--macho", "--indirect-symbols", caller)
export = address(r"^(0x\w+) +_abort$", "llvm-objdump", "--macho", "--exports-trie", provider)


def run(layout, control):
    slide, base, sp = (int(layout[k], 0) for k in ("slide", "provider", "stack"))
    pid = layout["pid"]
    cpu = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    # LLD arm64 executable __TEXT starts at 4 GiB, __got on the next page.
    text = slide + 0x100000000
    assert slot + slide == text + 0x4000
    cpu.mem_map(text, 0x8000)
    cpu.mem_write(text, caller.read_bytes()[:0x8000])
    cpu.mem_map(base, 0x4000)
    cpu.mem_write(base, provider.read_bytes()[:0x4000])
    cpu.mem_write(slot + slide, struct.pack("<Q", base + export))
    cpu.mem_map(sp - 0x4000, 0x4000)
    cpu.reg_write(UC_ARM64_REG_SP, sp)
    cpu.reg_write(UC_ARM64_REG_LR, text)
    if control == "return":
        cpu.mem_write(base + export, struct.pack("<I", 0xd65f03c0))  # ret
    if control == "exit":
        # mov w0, #134; mov x16, #1; svc #0x80
        cpu.mem_write(base + export, struct.pack("<III", 0x528010c0, 0xd2800030, 0xd4001001))
    calls = []
    result = dict(signal=None, exit=None, stdout_hex="", stderr_hex="", timed_out=False)

    def interrupt(vm, number, _):
        read = vm.reg_read
        pc = read(UC_ARM64_REG_PC)
        if number == 7:  # BRK
            assert bytes(vm.mem_read(pc, 4)) == struct.pack("<I", 0xd4200000 | (0xf06 << 5))
            result["fault"] = "brk"
            vm.emu_stop()
            return
        assert number == 2  # SVC
        insn, = struct.unpack("<I", vm.mem_read(pc - 4, 4))
        assert insn == 0xd4001001  # svc #0x80
        nr = read(UC_ARM64_REG_X16)
        calls.append(nr)
        if nr == 1:
            result["exit"] = read(UC_ARM64_REG_X0)
            vm.emu_stop()
            return
        if nr == 20:
            vm.reg_write(UC_ARM64_REG_X0, pid)
            vm.reg_write(UC_ARM64_REG_NZCV, (control == "getpid-error") << 29)
            return
        assert nr == 37 and calls == [20, 37]
        if control == "resume":
            return
        args = [read(r) for r in (UC_ARM64_REG_X0, UC_ARM64_REG_X1, UC_ARM64_REG_X2)]
        esr = 0x56000000 | ((insn >> 5) & 0xffff)
        result["signal"] = int(subprocess.check_output(
            [out / "dispatch", *map(str, [pid, esr, nr, *args])]))
        vm.emu_stop()

    cpu.hook_add(UC_HOOK_INTR, interrupt)
    cpu.emu_start(entry + slide, text, count=64)
    if cpu.reg_read(UC_ARM64_REG_PC) == text:
        result["return"] = cpu.reg_read(UC_ARM64_REG_X0)
    elif result["signal"] is None and result["exit"] is None and "fault" not in result:
        result["timed_out"] = True
    return calls, result


for layout in vectors["layouts"]:
    expected = vectors["expected"]
    calls, result = run(layout, "exit")
    assert calls == [1] and result["exit"] == 134 and result != expected
    for control, sequence in [("resume", [20, 37]), ("getpid-error", [20]), ("return", [])]:
        calls, result = run(layout, control)
        assert calls == sequence and result != expected
        assert result.get("return") == 93 if control == "return" else result.get("fault") == "brk"
    calls, result = run(layout, "normal")
    assert calls == [20, 37] and result == expected, result
    print(layout["name"], calls, result)
