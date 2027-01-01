#!/usr/bin/env python3
"""Cross-check src/abi.rs numbers against the L04 facts (xnu interface data).

Fails when a syscall number, Mach trap number, MIG id or message constant in
abi.rs disagrees with runtime/libsystem_kernel/facts/xnu-l04.json. Numbers the
facts file does not carry (signal numbers, SA_* flags, EXC_* values) are pinned by
tests/abi.rs with their header source named in PROVENANCE.json.
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
ROOT = HERE.parent.parent
facts = json.loads((ROOT / "runtime/libsystem_kernel/facts/xnu-l04.json").read_text())
abi = (HERE / "src/abi.rs").read_text()
if len(sys.argv) > 1:  # negative control: check an altered abi.rs
    abi = Path(sys.argv[1]).read_text()


def const(name):
    m = re.search(rf"pub const {name}: \w+ = \(?(-?[0-9a-fx_]+)", abi)
    if not m:
        raise SystemExit(f"facts: {name} missing from abi.rs")
    return int(m.group(1).replace("_", ""), 0)


bsd = {e["name"]: e["nr"] for e in facts["bsd"]}
traps = {e["name"]: e["nr"] for e in facts["mach"]}
mig = {r["name"]: r["id"] for s in facts["mig"].values() for r in s["routines"]}
consts = {k: v["value"] for k, v in facts["consts"].items()}

checks = [
    ("SYS_EXIT", bsd["exit"]),
    ("SYS_WRITE", bsd["write"]),
    ("SYS_GETPID", bsd["getpid"]),
    ("SYS_KILL", bsd["kill"]),
    ("SYS_SIGACTION", bsd["sigaction"]),
    ("SYS_SIGPROCMASK", bsd["sigprocmask"]),
    ("SYS_SIGPENDING", bsd["sigpending"]),
    ("SYS_SIGALTSTACK", bsd["sigaltstack"]),
    ("SYS_MPROTECT", bsd["mprotect"]),
    ("SYS_SETITIMER", bsd["setitimer"]),
    ("SYS_SIGSUSPEND", bsd["sigsuspend"]),
    ("SYS_SIGRETURN", bsd["sigreturn"]),
    ("SYS_PTHREAD_KILL", bsd["__pthread_kill"]),
    ("SYS_PTHREAD_SIGMASK", bsd["__pthread_sigmask"]),
    ("TRAP_THREAD_SELF", traps["thread_self_trap"]),
    ("TRAP_TASK_SELF", traps["task_self_trap"]),
    ("TRAP_HOST_SELF", traps["host_self_trap"]),
    ("MIG_TASK_SET_EXCEPTION_PORTS", mig["task_set_exception_ports"]),
    ("MIG_THREAD_SET_EXCEPTION_PORTS", mig["thread_set_exception_ports"]),
    ("MIG_HOST_SET_EXCEPTION_PORTS", mig["host_set_exception_ports"]),
    ("MACH_MSGH_BITS_COMPLEX", consts["MACH_MSGH_BITS_COMPLEX"]),
    ("MACH_MSG_TYPE_MOVE_SEND", consts["MACH_MSG_TYPE_MOVE_SEND"]),
    ("MACH_MSG_TYPE_MOVE_SEND_ONCE", consts["MACH_MSG_TYPE_MOVE_SEND_ONCE"]),
    ("MACH_MSG_TYPE_COPY_SEND", consts["MACH_MSG_TYPE_COPY_SEND"]),
    ("MACH_MSG_TYPE_MAKE_SEND", consts["MACH_MSG_TYPE_MAKE_SEND"]),
    ("MACH_MSG_TYPE_MAKE_SEND_ONCE", consts["MACH_MSG_TYPE_MAKE_SEND_ONCE"]),
    ("MACH_MSG_PORT_DESCRIPTOR", consts["MACH_MSG_PORT_DESCRIPTOR"]),
    ("MIG_TYPE_ERROR", consts["MIG_TYPE_ERROR"]),
]
bad = 0
for name, want in checks:
    got = const(name)
    # kern_return_t constants are stored as u32 in abi.rs
    if got != want and got != (want & 0xFFFFFFFF):
        print(f"facts: {name} = {got}, facts say {want}")
        bad += 1
print(f"facts: {len(checks)} checked, {bad} mismatched")
sys.exit(1 if bad else 0)
