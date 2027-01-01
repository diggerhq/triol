"""Host-side model of the v0 launch convention, for test configuration only.

This is a local fake, not the Tirol kernel and not gate evidence. It executes the
fixture's real AArch64 bytes in Unicorn (an independent CPU emulator) and answers
the three v0 synthetic BSD calls, so the payload logic can be exercised with good
and deliberately wrong kernel behavior. Memory is mapped from the segment fields
reported by llvm-objdump (see inspect_tool), not from pack.py.
"""
from dataclasses import dataclass, field

from unicorn import Uc, UcError, UC_ARCH_ARM64, UC_MODE_ARM, UC_HOOK_INTR, UC_HOOK_MEM_UNMAPPED
from unicorn import UC_PROT_READ, UC_PROT_WRITE, UC_PROT_EXEC
from unicorn import arm64_const as R

PAGE = 0x4000
STACK_TOP = 0x2_0000_0000          # single stack page [top - PAGE, top), guard below it
CHALLENGE_VA = 0x3_0000_0000       # read-only challenge page
SVC_0X80 = 0xD4001001
CARRY = 1 << 29
EBADF, ENOSYS = 9, 78
OPEN_FDS = {0, 1, 2}


@dataclass
class Faults:
    """Ways a broken kernel can misbehave. All False = correct v0 behavior."""
    pid_changes: bool = False       # second getpid returns a different pid
    pid_zero: bool = False          # getpid returns 0
    short_write: bool = False       # write returns fewer bytes than asked
    accept_bad_fd: bool = False     # write to an unopened fd "succeeds"
    wrong_errno: bool = False       # EBADF reported with another errno
    ignore_carry: bool = False      # never touches the carry flag
    map_guard: bool = False         # guard page below the stack is mapped
    x1: int = 16                    # length passed in x1
    challenge_at_x0: bool = True    # x0 points at the challenge


@dataclass
class Outcome:
    exit_status: int = None
    fault_addr: int = None
    fault_pc: int = None
    writes: list = field(default_factory=list)   # (fd, bytes, result, carry)
    calls: list = field(default_factory=list)    # selectors in order
    error: str = None


def run(image: bytes, report: dict, challenge: bytes, faults: Faults = Faults(), pid=42,
        sp=STACK_TOP, limit=10_000) -> Outcome:
    out = Outcome()
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    vmaddr, vmsize = report["vmaddr"], report["vmsize"]
    uc.mem_map(vmaddr, vmsize, UC_PROT_READ | UC_PROT_EXEC)
    uc.mem_write(vmaddr, image[:report["filesize"]])
    uc.mem_map(STACK_TOP - PAGE, PAGE, UC_PROT_READ | UC_PROT_WRITE)
    if faults.map_guard:
        uc.mem_map(STACK_TOP - 2 * PAGE, PAGE, UC_PROT_READ | UC_PROT_WRITE)
    uc.mem_map(CHALLENGE_VA, PAGE, UC_PROT_READ)
    uc.mem_write(CHALLENGE_VA, challenge)
    for r in range(31):
        uc.reg_write(R.UC_ARM64_REG_X0 + r if r < 29 else (R.UC_ARM64_REG_X29, R.UC_ARM64_REG_X30)[r - 29], 0)
    uc.reg_write(R.UC_ARM64_REG_X0, CHALLENGE_VA if faults.challenge_at_x0 else 0)
    uc.reg_write(R.UC_ARM64_REG_X1, faults.x1)
    uc.reg_write(R.UC_ARM64_REG_SP, sp)
    uc.reg_write(R.UC_ARM64_REG_NZCV, 0)
    pids = iter([0 if faults.pid_zero else pid, (pid + 1) if faults.pid_changes else (0 if faults.pid_zero else pid)])

    def ret(value, err):
        uc.reg_write(R.UC_ARM64_REG_X0, value)
        if faults.ignore_carry:
            return
        nzcv = uc.reg_read(R.UC_ARM64_REG_NZCV)
        uc.reg_write(R.UC_ARM64_REG_NZCV, (nzcv | CARRY) if err else (nzcv & ~CARRY))

    def on_intr(uc, intno, _):
        pc = uc.reg_read(R.UC_ARM64_REG_PC)
        word = int.from_bytes(uc.mem_read(pc - 4, 4), "little")
        if intno != 2 or word != SVC_0X80:
            out.error = f"unexpected exception {intno} at {pc - 4:#x} ({word:#010x})"
            uc.emu_stop()
            return
        sel = uc.reg_read(R.UC_ARM64_REG_X16)
        out.calls.append(sel)
        x0, x1, x2 = (uc.reg_read(getattr(R, f"UC_ARM64_REG_X{i}")) for i in range(3))
        if sel == 1:
            out.exit_status = x0 & 0xFF
            uc.emu_stop()
        elif sel == 20:
            ret(next(pids, pid), False)
        elif sel == 4:
            if x0 not in OPEN_FDS and not faults.accept_bad_fd:
                ret(ENOSYS if faults.wrong_errno else EBADF, True)
                out.writes.append((x0, b"", None, True))
                return
            data = bytes(uc.mem_read(x1, x2))
            n = x2 - 1 if faults.short_write else x2
            out.writes.append((x0, data[:n], n, False))
            ret(n, False)
        else:
            ret(ENOSYS, True)

    def on_unmapped(uc, access, addr, size, value, _):
        out.fault_addr = addr
        out.fault_pc = uc.reg_read(R.UC_ARM64_REG_PC)
        return False

    uc.hook_add(UC_HOOK_INTR, on_intr)
    uc.hook_add(UC_HOOK_MEM_UNMAPPED, on_unmapped)
    try:
        uc.emu_start(report["pc"], vmaddr + vmsize, count=limit)
    except UcError as e:
        if out.fault_addr is None:
            out.error = str(e)
    if out.exit_status is None and out.fault_addr is None and out.error is None:
        out.error = "did not exit"
    return out


def transcript(sequence):
    """Model the T0 serial records for a launch sequence of (launch, Outcome)."""
    lines = ["T0 BOOT 14"]
    for n, o in sequence:
        lines.append(f"T0 START {n}")
        for fd, data, res, err in o.writes:
            if not err and fd in (1, 2):
                lines.append(f"T0 DATA {n} {fd} {data.hex()}")
        if o.fault_addr is not None:
            lines.append(f"T0 FAULT {n} GUARD")
        elif o.exit_status is not None:
            lines.append(f"T0 EXIT {n} {o.exit_status}")
    lines += ["T0 CLEAN 0 0", "T0 END"]
    return "\n".join(lines) + "\n"
