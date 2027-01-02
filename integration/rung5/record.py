"""I02-3. Run in compose.sh's scratch tree after build.sh. Apache-2.0."""
import hashlib
import json
from pathlib import Path
import runpy
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
I02 = Path("research/darling-userland")
C05 = Path("controls/c05/build")
KERNEL = "/usr/lib/system/libsystem_kernel.dylib"
SYSTEM = "/usr/lib/libSystem.B.dylib"
DYLD = "/usr/lib/dyld"
START = "runtime/start/target/debug/tstart"
TOOLS = {"echo": "shell_cmds", "cat": "text_cmds", "ls": "file_cmds"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def header(path):
    """Keep load-command offsets for independent diagnosis (thin arm64 only)."""
    data = path.read_bytes()
    magic, cpu, _, _, count, size, flags = struct.unpack_from("<7I", data)
    require((magic, cpu) == (0xfeedfacf, 0x100000c) and 32 + size <= len(data), path)
    result = {"flags": hex(flags)}
    offset = 32
    deps = 0
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", data, offset)
        require(8 <= length <= 32 + size - offset, path)
        if cmd == 0x2c:
            require(length == 24, path)
            start, extent, cryptid = struct.unpack_from("<III", data, offset + 8)
            result["encryption"] = dict(at=offset, start=start, size=extent, cryptid=cryptid)
        if cmd in (0xc, 0x80000018, 0x8000001f, 0x80000023, 0x20):
            deps += 1
            if deps == 33:
                at, = struct.unpack_from("<I", data, offset + 8)
                name = data[offset + at:offset + length].split(b"\0")[0].decode()
                result["dependency_33"] = dict(at=offset, command=hex(cmd), path=name)
        offset += length
    require(offset == 32 + size, path)
    return result


def closure(build, name):
    parse = runpy.run_path(str(I02 / "inventory.py"))["parse"]
    rows = json.loads((I02 / "table.json").read_text())["rows"]
    exe = build / "src/external" / TOOLS[name] / name
    main, = parse(exe)
    require(main["arch"] == "arm64" and main["type"] == "execute", exe)
    images = {"/bin/" + name: exe, DYLD: C05 / "dyld"}
    pending = main["deps"] + main["reexports"]
    # Breadth first, including cycles, with exactly one final provider per name.
    for path in pending:
        if path in images:
            continue
        if path == KERNEL:
            source = Path("controls/l04/libsystem_kernel.dylib")
        else:
            row, = [r for r in rows if r["install_name"] == path
                    and "firstpass" not in r["image"] and not r["image"].endswith("_arm64")]
            source = build / row["image"]
        info, = parse(source)
        require((info["arch"], info["type"], info["id"]) == ("arm64", "dylib", path), source)
        if path != KERNEL:
            require(all(info[k] == row[k] for k in ("deps", "reexports")), source)
        images[path] = source
        pending.extend(info["deps"] + info["reexports"])
    require(SYSTEM in images and KERNEL in images, "missing system providers")
    return images


def launch(folder, argv, images, omit=None):
    folder.mkdir()
    cmd = [START, "--main", argv[0], "--out", str(folder), "--env", "LC_ALL=C"]
    slides = {p: 0x200000000 + i * 0x1000000 for i, p in enumerate(sorted(images))}
    for path, source in images.items():
        if path == omit:
            continue
        if path == DYLD:
            cmd.extend(["--interp", f"{path}={source}"])
        else:
            value = 0x100000000 if path == argv[0] else slides[path]
            cmd.extend(["--image", f"{path}={source}", "--slide", f"{path}={value:#x}"])
    for arg in argv:
        cmd.extend(["--arg", arg])
    (folder / "command.json").write_text(json.dumps(cmd))
    p = subprocess.run(cmd, stdout=subprocess.PIPE, timeout=30)
    (folder / "launcher.json").write_bytes(p.stdout)
    record = json.loads(p.stdout)
    require(record["v"] == 0 and p.returncode == int(record["status"] != "ok"), cmd)
    if p.returncode:
        return record
    qemu = runpy.run_path("runtime/start/tools/run.py")["qemu"]
    serial = qemu(str(folder), str(C05 / "kernel.elf"), 10)
    require(serial.startswith("C05 K BOOT\n"), "no C05 serial")
    return dict(v=0, status="guest", serial=serial)


def run(build, out):
    out.mkdir()
    # Exercise this exact launch and serial path even on a wholly refused corpus.
    fixtures = {"/bin/probe": Path("controls/probe"), DYLD: C05 / "dyld",
                SYSTEM: C05 / "libSystem.B.dylib"}
    control = launch(out / "control", ["/bin/probe"], fixtures)
    require("C05 K EXIT status=0 via=libSystem" in control.get("serial", ""), control)
    (out / "control.txt").write_text(control["serial"])
    hashes = {"v": 0, "inputs": {}, "stores": {},
              "control": {k: sha(v) for k, v in fixtures.items()},
              "kernel": sha(C05 / "kernel.elf"), "cases": sha(HERE / "cases.json")}
    results = {}
    headers = {}
    for case in json.loads((HERE / "cases.json").read_text())["cases"]:
        argv = case["argv"]
        name = Path(argv[0]).name
        images = closure(build, name)
        for key in (argv[0], SYSTEM):
            headers[key] = header(images[key])
        hashes["stores"][name] = list(images)
        for path, source in images.items():
            digest = sha(source)
            require(hashes["inputs"].setdefault(path, digest) == digest, path)
        results[name] = launch(out / name, argv, images)
        print(name, len(images), results[name])
        if results[name].get("reason") == "encryption_info":
            # Check that the main alone is sufficient, without dyld or any dylib.
            minimal = launch(out / (name + "-alone"), argv, {argv[0]: images[argv[0]]})
            require(minimal == results[name], f"{name}: refusal depends on store")
        if name == "echo":
            # Retain every transitive provider in the negative control.
            results["omit"] = launch(out / "omit", argv, images, SYSTEM)
            print("omit", len(images) - 1, results["omit"])
            if results["omit"].get("reason") != "missing_dylib":
                # A refused main may mask lookup. Change only the main for this pair.
                hashes["inputs"]["/bin/probe"] = sha(Path("controls/probe"))
                for label, omit in (("probe", None), ("probe-omit", SYSTEM)):
                    test = {"/bin/probe": Path("controls/probe")}
                    test.update((p, f) for p, f in images.items() if p != argv[0])
                    results[label] = launch(out / label, ["/bin/probe"], test, omit)
                    print(label, len(test) - int(bool(omit)), results[label])
    for key, data in (("images", hashes), ("headers", headers), ("observations", results)):
        (out / (key + ".json")).write_text(json.dumps(data, indent=2) + "\n")


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]))
