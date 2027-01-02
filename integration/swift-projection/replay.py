# SPDX-License-Identifier: Apache-2.0
"""Check one real projectedValue call and the pre-main Darling control."""

import json
import re
import runpy
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
QEMU = runpy.run_path(str(HERE.parents[1] / "runtime/start/tools/run.py"))["qemu"]
VECTOR = json.loads((HERE / "vector.json").read_text())
APP = "/System/Library/Frameworks/AppIntents.framework/Versions/A/AppIntents"
CORE = "/usr/lib/swift/libswiftCore.dylib"
KERNEL = "/usr/lib/system/libsystem_kernel.dylib"
GETTER = "_$s10AppIntents15IntentParameterC14projectedValueACyxGvg"


def require(ok, detail):
    if not ok:
        raise SystemExit(f"FAIL {detail}")


def exports(path):
    lines = subprocess.check_output(
        ["llvm-objdump", "--macho", "--exports-trie", path], text=True
    ).splitlines()
    return {
        row.split()[1]: int(row.split()[0], 16) for row in lines if row.startswith("0x")
    }


def check_calls(trace, pcs):
    calls = []
    for block in trace.split(" PC=")[1:]:
        pc = int(block.split()[0], 16)
        registers = dict(re.findall(r"(X\d\d)=([\da-fA-F]+)", block))
        name = pcs[pc]
        arg = int(registers["X20" if name == "getter" else "X00"], 16)
        calls.append((name, arg))
    print("trace", [(name, hex(arg)) for name, arg in calls])
    require(
        [name for name, _ in calls]
        == ["entry", "allocate", "getter", "retain", "release", "release"],
        calls,
    )
    obj = calls[2][1]
    require(obj and all(arg == obj for _, arg in calls[3:]), "object mismatch")


def replay(label, images):
    main = VECTOR["main"]
    args = ["--aliases", "--main", main]
    slides = {}
    for i, (name, path) in enumerate(images.items()):
        slides[name] = 0x100000000 if not i else 0x200000000 + i * 0x1000000
        args.extend(["--image", f"{name}={path}"])
    for name, slide in slides.items():
        args.extend(["--slide", f"{name}={slide:#x}"])
    out = Path.cwd() / label
    for tool in ("plan", "start"):
        cmd = [f"host/debug/t{tool}", *args]
        if tool == "start":
            cmd.extend(
                [
                    "--interp",
                    "/usr/lib/dyld=dyld-lookup",
                    "--verify-signatures",
                    "--large-store",
                    "--arg",
                    main,
                    "--out",
                    out,
                ]
            )
        result = subprocess.run(cmd, check=False, stdout=subprocess.PIPE, text=True)
        Path(f"{label}-{tool}.json").write_text(result.stdout)
        require(result.returncode == 0, result.stdout[:600])
        data = json.loads(result.stdout)
        require(data["status"] == "ok", tool)
        if tool == "plan":
            entry = int(data["entry"]["pc"], 16)
    swift = exports(images[CORE])
    pcs = {entry: "entry", slides[APP] + exports(images[APP])[GETTER]: "getter"}
    for func, name in [
        ("_swift_allocObject", "allocate"),
        ("_swift_retain", "retain"),
        ("_swift_release", "release"),
    ]:
        pcs[slides[CORE] + swift[func]] = name
    print(label, {name: hex(pc) for pc, name in pcs.items()}, flush=True)
    serial = QEMU(str(out), "kernel.elf", 15, list(pcs))
    print(serial, flush=True)
    trace = (out / "calls.log").read_text()
    require("C05 K ENTER" in serial and "C05 HOST TIMEOUT" not in serial, label)
    if label == "l04":
        check_calls(trace, pcs)
        require(
            f"C05 K EXIT status={VECTOR['success']} " in serial
            and "el1_traps=0 done" in serial
            and "FAULT" not in serial,
            label,
        )
    else:
        fault = slides[KERNEL] + int(VECTOR["control_offset"], 16)
        require(
            not trace.strip()
            and "C05 K EXIT" not in serial
            and f"C05 K FAULT ec=0x15 iss=0x0 elr={fault:#x} el0_traps=1 el1_traps=0 fault"
            in serial,
            "unexpected Darling stop",
        )


if __name__ == "__main__":
    store, core, l04, original = map(Path, sys.argv[1:])
    images = {VECTOR["main"]: "client", APP: "provider/AppIntents", CORE: core}
    images.update({name: store / name.lstrip("/") for name in VECTOR["libraries"]})
    for label, kernel in [("l04", l04), ("original", original)]:
        images[KERNEL] = kernel
        replay(label, images)
    print("PASS Swift projection and pre-entry negative control")
