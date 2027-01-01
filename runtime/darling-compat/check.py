#!/usr/bin/env python3
"""Check the linked arm64 implementation and the pinned source witnesses."""
import csv
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
LIB = "libdarling_compat.dylib"
with (HERE / "choices.tsv").open() as f:
    ROWS = list(csv.DictReader(f, delimiter="\t"))
NAMES = {r["symbol"] for r in ROWS}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_policy(rows, src=None):
    require(len(rows) == len(NAMES) == 24, "private inventory")
    for row in rows:
        name, action = row["symbol"], row["action"]
        path, number = row["caller"].split(":")
        require(row["reason"], name)
        # The offline lane uses the same five void hooks as the pinned header.
        # On replay independently require the declaration at the call site.
        if action == "noop":
            if src:
                declared_void = re.search(rf"extern void {name[1:]}\(",
                                          (src / path).read_text())
            else:
                declared_void = name in {
                    "_kqueue_atfork", "_kqueue_closed_fd", "___darling_kqueue_fork_prepare",
                    "___darling_kqueue_fork_parent", "___darling_kqueue_fork_child",
                }
            require(declared_void, f"unsafe noop {name}")
        if src:
            caller = (src / path).read_text()
            line = caller.splitlines()[int(number) - 1]
            symbol = name[1:]
            require(re.search(rf"\b{symbol}\b", line), row["caller"])
            if name == "_kqueue_close":
                require(re.search(r"if\s*\(kqueue_close\(", line), "lost close branch")
            if name == "___darling_tsd_slot_offset":
                require("offset != ~0UL" in caller and action == "absent", name)
            if name == "___darling_rseq_cpu_id_offset":
                require("rseq_offset != 0" in caller and action == "zero64", name)
            if name == "__mach_fork_parent":
                impl = (src / "xnu/libsyscall/mach/mach_init.c").read_text()
                require(re.search(r"int _mach_fork_parent\(void\)\s*\{[^}]*return 0;", impl)
                        and action == "zero", name)
            if name.startswith("_work_interval_instance_"):
                impl = (src / "xnu/libsyscall/wrappers/work_interval.c").read_text()
                require(symbol + "(" in impl and "dserver_rpc_work_interval_instance(" in impl
                        and action.isdecimal(),
                        "lost interval implementation")


def policy_test(src=None):
    check_policy(ROWS, src)
    bad = [dict(r, action="noop") if r["symbol"] == "_kqueue_close" else r for r in ROWS]
    try:
        check_policy(bad, src)
    except ValueError as e:
        require(str(e) == "unsafe noop _kqueue_close", str(e))
    else:
        raise ValueError("accepted no-op for consumed kqueue_close result")
    print("PASS rejected no-op kqueue_close")


def inspect(lib):
    def dump(*args):
        return subprocess.check_output(["llvm-objdump", "--macho", *args, lib], text=True)

    exports = {name: int(addr, 16) for addr, name in re.findall(
        r"^0x(\w+)\s+(\S+)", dump("--exports-trie"), re.M)}
    require(exports.keys() == NAMES, exports.keys() ^ NAMES)
    data = dump("--full-contents", "--section=__data")
    start = int(re.search(r"__data:\n\s*([\da-f]+) ", data).group(1), 16)
    require("ffffffff ffffffff 00000000 00000000" in data, "TLS sentinels")
    code = {}
    for line in dump("-d").splitlines():
        match = re.match(r"\s*([\da-f]+):\s+(?:[\da-f]{2} ){3}[\da-f]{2}\s+(.+)", line)
        if match:
            code[int(match[1], 16)] = " ".join(match[2].split())
    svc, = [pc for pc, ins in code.items() if ins == "svc #0x80"]
    require(code[svc + 4] == "brk #0x4c04", "unsupported must stop")
    for row in ROWS:
        name, action = row["symbol"], row["action"]
        pc = exports[name]
        if action in ("absent", "zero64"):
            require(pc == start + (8 if action == "zero64" else 0), name)
            continue
        if action in ("init", "queue"):
            target = "___libkernel_init" if action == "init" else "_kqueue"
            if action == "init":
                for i in range(1, 4):
                    require(code[pc] == f"mov x{i}, x{i+1}", name)
                    pc += 4
            require(code[pc].startswith("b ") and code[pc].endswith("stub for: " + target), name)
            continue
        if action == "tsd":
            expected = ["mrs x0, TPIDRRO_EL0", "and x0, x0, #0xfffffffffffffff8",
                        f"cbz x0, {pc+16:#x}", "ret"]
            require([code[pc+i*4] for i in range(4)] == expected, name)
            pc += 16
            action = "60000"
        if action.isdecimal():
            expected = [f"mov x16, #{int(action):#x}", f"b {svc:#x}"]
        else:
            expected = {"noop": ["ret"], "zero": ["mov w0, #0x0", "ret"]}[action]
        require([code[pc+i*4] for i in range(len(expected))] == expected, name)
    print("PASS 24 exports, data, adapters, returns and trap paths")


def link_test(kernel, dest):
    # The offline consumer takes every address, including both data symbols.
    source = ".data\n.globl _refs\n_refs:\n" + "".join(
        f".quad {name}\n" for name in sorted(NAMES))
    obj = dest / "refs.o"
    subprocess.run(["clang", "--target=arm64-apple-macos14", "-x", "assembler", "-c",
                    "-", "-o", obj], input=source, text=True, check=True)
    cmd = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
           "-dylib", "-o", dest / "refs.dylib", obj]
    subprocess.run(cmd + [dest / LIB], check=True)
    mutant = dest / "without"
    subprocess.run([HERE / "build.sh", kernel, mutant], check=True,
                   env=dict(os.environ, DROP_SLEEP="1"))
    result = subprocess.run(cmd + [mutant / LIB], capture_output=True, text=True)
    errors = re.findall(r"undefined symbol: (\S+)", result.stderr)
    require(result.returncode and errors == ["___darling_nanosleep"], result.stderr)
    print("PASS offline link and missing nanosleep control")


if __name__ == "__main__":
    policy_test()
    with tempfile.TemporaryDirectory() as tmp:
        dest = Path(tmp)
        l04 = runpy.run_path(str(HERE.parent / "libsystem_kernel/tools/run.py"))
        kernel = l04["build"](str(dest / "kernel"), None)
        subprocess.run([HERE / "build.sh", kernel, dest], check=True)
        inspect(dest / LIB)
        link_test(kernel, dest)
