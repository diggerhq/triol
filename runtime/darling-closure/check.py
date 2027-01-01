#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Check exact providers, linked instructions and missing-import controls."""
from pathlib import Path
import re
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REQUIRED = set((HERE / "imports.txt").read_text().splitlines())
ROUTES = {
    "_mach_port_type": "__kernelrpc_mach_port_type_trap",
    "_mach_port_get_attributes": "__kernelrpc_mach_port_get_attributes_trap",
    "_chmod": "___chmod", "_fchmod": "___fchmod", "_rename": "___rename",
    "_unlinkat": "___unlinkat", "_shm_open": "___shm_open",
    "_pselect$DARWIN_EXTSN": "___pselect", "_openat": "___openat",
}
REFUSED = """___darling_sandbox_mark_applied ___darling_get_process_responsibility
_posix_spawnattr_setexceptionports_np _posix_spawnattr_setmacpolicyinfo_np
_getiopolicy_np _mach_msg_server_once _mach_port_get_context _mach_port_set_context
_mig_dealloc_special_reply_port _mig_deallocate _mig_get_special_reply_port
_mig_put_reply_port _proc_get_dirty _proc_set_dirty _proc_track_dirty _syscall _utimensat
_posix_spawn_file_actions_addopen _posix_spawnattr_setbinpref_np""".split()
STRINGS = {"_mig_strncpy", "_mig_strncpy_zerofill"}


def run(*argv):
    return subprocess.check_output(argv, cwd=out, text=True)


def exports(lib):
    lines = run("llvm-objdump", "--macho", "--exports-trie", lib).splitlines()
    return {s.split()[1]: int(s.split()[0], 16) for s in lines if s.startswith("0x")}


def verify(lib):
    table = exports(lib)
    assert REQUIRED <= table.keys(), REQUIRED - table.keys()
    assert len({table[x] for x in REQUIRED}) == 30
    assert not run("llvm-nm", "-u", lib).strip()
    text = run("llvm-objdump", "--macho", "--disassemble", lib)
    code = {int(a, 16): int.from_bytes(bytes.fromhex(b), "little")
            for a, b in re.findall(r"^\s*([0-9a-f]+):\s+((?:[0-9a-f]{2} ){3}[0-9a-f]{2})", text, re.M)}
    for name, target in ROUTES.items():
        pc = table[name]
        if name == "_shm_open":
            assert [code[pc+i] for i in (0, 4, 8)] == [0x52800002, 0x36480041, 0xb94003e2]
            pc += 12
        if name == "_openat":
            assert [code[pc+i] for i in (0, 4, 8)] == [0x52800003, 0x36480042, 0xb94003e3]
            pc += 12
        delta = table[target] - pc
        assert code[pc] == (0x14000000 | ((delta // 4) & 0x3ffffff)), name
    for i, name in enumerate(REFUSED):
        pc = table[name]
        assert [code[pc+j] for j in (0, 4, 8)] == [
            0xd2800010 | ((60100+i) << 5), 0xd4001001, 0xd42980a0], name
    return table


with tempfile.TemporaryDirectory() as out:
    run(HERE / "build.sh", out)
    assert REQUIRED == set(REFUSED) | set(ROUTES) | STRINGS
    assert len([x for x in REQUIRED if x.startswith("___darling_")]) == 2
    verify("closure.dylib")
    assert not REQUIRED.intersection(exports("libsystem_kernel.dylib"))
    consumer = Path(out) / "consumer.S"
    consumer.write_text(".text\n.globl _main\n_main:\nret\n.data\n" +
                        "".join(".quad " + name + "\n" for name in sorted(REQUIRED)))
    run("clang", "--target=arm64-apple-macos14", "-c", consumer, "-o", "consumer.o")
    link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
            "-no_fixup_chains", "-o", "consumer", "consumer.o"]
    run(*link, "closure.dylib")
    binds = run("llvm-objdump", "--macho", "--bind", "consumer")
    assert {s.split()[-1] for s in binds.splitlines() if "libsystem_kernel " in s} == REQUIRED
    # Drop one provider at a time without mutating either prerequisite.
    for missing in ("___darling_sandbox_mark_applied", "_mig_strncpy_zerofill", "_openat", "_utimensat",
                    "_posix_spawn_file_actions_addopen", "_posix_spawnattr_setbinpref_np"):
        run("ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
            "-dylib", "-unexported_symbol", missing, "-o", "minus.dylib",
            *[p for p in sorted(Path(out).glob("*.o")) if p.name != "consumer.o"])
        assert REQUIRED - exports("minus.dylib").keys() == {missing}
        result = subprocess.run(link + ["minus.dylib"], cwd=out, capture_output=True, text=True)
        assert result.returncode and missing in result.stderr, result.stderr
    run("clang", "--target=aarch64-linux-gnu", "-nostdlib", "-static", "-fuse-ld=lld",
        "-ffreestanding", "-O2", HERE / "strings.c", HERE / "test-strings.c", "-o", "test")
    run("qemu-aarch64", "./test")
    # Exercise the same assembly on arm64 with a capture point instead of
    # invoking a syscall. Poison the register and leave mode on the stack
    # in both cases so an unconditional load or direct forwarding fails.
    adapter = (HERE / "closure.S").read_text().split("_shm_open:\n", 1)[1].split("b ___shm_open", 1)[0]
    Path(out, "mode.S").write_text("""
.text
.globl _start
_start:
    mov w2, #384
    str w2, [sp, #-16]!
    mov w2, #99
    mov w1, #0x202
    bl adapter
    cmp w2, #384
    b.ne fail
    mov w2, #99
    mov w1, #2
    bl adapter
    cbnz w2, fail
    mov x0, #0
    b exit
fail:
    mov x0, #1
exit:
    mov x8, #93
    svc #0
adapter:
""" + adapter + "ret\n")
    run("clang", "--target=aarch64-linux-gnu", "-nostdlib", "-static", "-fuse-ld=lld",
        "mode.S", "-o", "mode")
    run("qemu-aarch64", "./mode")
    print("PASS 30 provider bindings, 9 routes, 19 refusal sequences, 6 missing exports, 20 copy cases, 2 shm_open mode cases")
