"""I02-2 local diagnostics only. Apache-2.0."""
import csv
import hashlib
import json
from pathlib import Path
import runpy
import struct
import subprocess
import sys

i02 = Path("research/darling-userland")
ev = i02 / "eval"
rows = json.loads((i02 / "table.json").read_text())["rows"]
corpus = json.loads(Path("qa/external/cases/jq-1.8.2-macos-arm64.json").read_text())
inventory = runpy.run_path(str(i02 / "inventory.py"))["parse"]
qemu = runpy.run_path("runtime/start/tools/run.py")["qemu"]
kernel = "/usr/lib/system/libsystem_kernel.dylib"
l04 = "l04/libsystem_kernel.dylib"
dyld = "c05/build/dyld"
tool = "runtime/start/target/debug/tstart"


def require(ok, message):
    if not ok:
        sys.exit(message)


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def command(args):
    p = subprocess.run(args, text=True, stdout=subprocess.PIPE, timeout=30)
    require(p.returncode in (0, 1), f"tool failed: {args[0]} {p.returncode}")
    return p


def guest(folder):
    serial = qemu(folder, "c05/build/kernel.elf", 10)
    print(serial, end="")
    return serial.splitlines()[-1]


def launch(label, main, file, images, argv, variant="."):
    folder = Path(label)
    folder.mkdir(exist_ok=True)
    cmd = [str(Path(variant) / tool), "--out", label, "--main", main,
           "--image", f"{main}={file}", "--interp", f"/usr/lib/dyld={dyld}",
           "--image", f"{kernel}={l04}", "--slide", f"{main}=0x100000000",
           "--slide", f"{kernel}=0x200000000"]
    for path, source in images.items():
        cmd.extend(["--image", f"{path}={source}"])
    for arg in argv:
        cmd.extend(["--arg", arg])
    p = command(cmd)
    record = json.loads(p.stdout)
    print(label, p.stdout.strip())
    require((record["status"] == "ok") == (p.returncode == 0), label)
    if not p.returncode:
        return "guest", guest(label)
    return record["reason"], record["detail"]


def controls():
    require(digest("jq-macos-arm64") == corpus["artifact"]["sha256"], "wrong jq")
    commands = subprocess.check_output(
        ["llvm-objdump", "--macho", "--private-headers", l04], text=True)
    for name in ("LC_CODE_SIGNATURE", "LC_DYSYMTAB"):
        require(f"cmd {name}\n" in commands, f"L04 missing {name}")
        print("L04", name)
    probe = command([str(ev / "probe.sh"), "probe", l04, dyld])
    print(probe.stdout.strip())
    require(probe.returncode == 0, "empty probe refused")
    stop = guest("probe")
    require("C05 K EXIT status=0 " in stop and "el1_traps=0 done" in stop, stop)
    reason, detail = launch("without-C03-3", "/bin/probe", "probe/probe", {},
                            ["probe"], "no-link")
    require(reason == "unsupported_command" and "cmd: 29 }" in detail and kernel in detail,
            "expected command 29 in L04")
    for variant in ("no-start", "."):
        p = command(["python3", "-I", str(ev / "preflight.py"), str(Path(variant) / tool),
                     dyld, l04, "jq-macos-arm64", "isolated"])
        require(p.returncode == 0, "I02-eval isolation failed")
        Path(variant, "isolated.log").write_text(p.stdout)
        cap, *cases = p.stdout.splitlines()
        print(variant, cap)
        if variant == "no-start":
            require("too many entries" in cap and "libcommonCrypto" in cap, "expected slot 33")
        else:
            require("malformed" in cap and "libSystem.B.dylib" in cap, "capacity failed")
            require(len(cases) == 15 and all("missing_dylib" in c for c in cases), "jq isolation")


def closure(build):
    system, = [r for r in rows if r["image"].endswith("/libSystem.B.dylib")]
    names = list(dict.fromkeys(system["reexports"]))
    require((build / system["image"]).is_file(), f"missing final libSystem under {build}")
    require(len(rows) == 398 and len(names) == 36, "wrong I02 table")
    names.remove(kernel)
    images = {}
    with open("images.sha256", "w") as hashes:
        for path in [system["install_name"], *names]:
            row, = [r for r in rows if r["install_name"] == path
                    and "firstpass" not in r["image"] and not r["image"].endswith("_arm64")]
            source = build / row["image"]
            info, = inventory(source)
            require(info["arch"] == "arm64" and info["type"] == "dylib"
                    and info["id"] == path and info["reexports"] == row["reexports"]
                    and info["deps"] == row["deps"], f"I02 mismatch: {path}")
            images[path] = source
            print(digest(source), row["image"], file=hashes)
    return images


def header(source):
    # Independent cross-check on the arm64 inputs verified by inventory().
    data = source.read_bytes()
    count, _, flags = struct.unpack_from("<III", data, 16)
    commands = {}
    offset = 32
    for _ in range(count):
        cmd, size = struct.unpack_from("<II", data, offset)
        require(size >= 8 and offset + size <= len(data), source)
        commands[offset] = (cmd, data[offset:offset+size])
        offset += size
    return flags, commands


def sample(build, images):
    # Use the same empty main object as I02-eval. Each selected image becomes
    # a required dependency so the planner actually visits it.
    with open("results.tsv", "w") as f:
        tsv = csv.writer(f, delimiter="\t", lineterminator="\n")
        tsv.writerow(["image", "sha256", "reason", "stop", "owner", "classification"])
        for i, (path, source) in enumerate(list(images.items())[1:21], 1):
            label = f"sample-{i:02}"
            exe = f"{label}.macho"
            subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                            "14.0", "14.0", "-no_uuid", "-no_adhoc_codesign",
                            "-no_function_starts", "-no_data_in_code_info", "-pagezero_size",
                            "0x4000", "-o", exe, "probe/probe.o", "-needed_library", source],
                           check=True)
            subprocess.run(["python3", "-I", "runtime/start/tools/round_linkedit.py", exe],
                           check=True)
            require(inventory(exe)[0]["deps"] == [path], label)
            reason, detail = launch(label, "/bin/probe", exe, images, ["probe"])
            require(f'image: "{path}"' in detail and "PlanError" in detail, detail)
            flags, commands = header(source)
            if reason == "weak_definition_coalescing":
                require(flags & 0x10000, detail)
                stop = "MH_BINDS_TO_WEAK"
                owner = "A12 / I02-2-3"
            elif reason == "encryption_info":
                enc, = [b for cmd, b in commands.values() if cmd == 0x2c]
                require(struct.unpack_from("<I", enc, 16)[0] == 0, detail)
                stop = "LC_ENCRYPTION_INFO_64 cryptid=0"
                owner = "A12 / I02-2-2"
            else:
                sys.exit(f"unexpected first stop: {detail}")
            tsv.writerow([source.relative_to(build), digest(source), reason, stop, owner, "new"])


def main(build):
    controls()
    images = closure(build)
    args = ("/bin/jq", "jq-macos-arm64", images, corpus["cases"][0]["argv"])
    reason, detail = launch("without-C05-2", *args, "no-start")
    # The first three entries are jq, dyld and L04.
    require(reason == "store" and "too many entries" in detail and list(images)[29] in detail,
            "expected store slot 33")
    print("without-C05-2 slot 33 confirmed")
    reason, detail = launch("jq", *args)
    system = "/usr/lib/libSystem.B.dylib"
    require(reason == "malformed" and system in detail and "too many dependencies" in detail
            and "at: 3584" in detail, detail)
    _, commands = header(images[system])
    reexports = [off for off, (cmd, _) in commands.items() if cmd == 0x8000001f]
    require(len(reexports) == 36 and reexports[32] == 3584, "unexpected dependency order")
    data = commands[3584][1]
    name = data[struct.unpack_from("<I", data, 8)[0]:].split(b"\0")[0].decode()
    print("jq A12 / I02-2-1 new: LC_REEXPORT_DYLIB #33", name)
    sample(build, images)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
