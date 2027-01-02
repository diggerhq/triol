"""Write a fresh I07 evidence directory outside the checkout."""
import csv
import hashlib
import json
from pathlib import Path
import shutil
import sys

from gaps import imports, PREFIX, SYSTEM, tbd


def read(file):
    return json.loads(Path(file).read_text())


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def route(sym, prior, exports):
    if sym in exports[SYSTEM]:
        return SYSTEM, "C04"
    if sym.startswith("_c06_"):
        return "/usr/lib/libc06.dylib", "C06"
    if sym.startswith(("__test_", "_test_", "_dispatch_test_")):
        return "test harness", "K04-2-2"
    if sym.startswith(("_dispatch_", "__dispatch_")):
        return PREFIX + "libdispatch.dylib", "R02"
    if sym in prior and prior[sym]["ticket"] != "-":
        row = prior[sym]
        return PREFIX + row["darwin"] + ".dylib", row["ticket"]
    if sym in exports[PREFIX + "libsystem_m.dylib"]:
        return PREFIX + "libsystem_m.dylib", "L12"
    if sym in exports[PREFIX + "libsystem_kernel.dylib"] or sym.startswith("_mach_"):
        return PREFIX + "libsystem_kernel.dylib", "L04"
    if sym in exports[PREFIX + "libsystem_c.dylib"]:
        return PREFIX + "libsystem_c.dylib", "L05"
    if sym in {"_user_from_uid", "_group_from_gid", "_mbr_identifier_translate"}:
        return PREFIX + "libsystem_info.dylib", "L11"
    if sym == "_humanize_number":
        return "/usr/lib/libutil1.0.dylib", "I07-1"
    if sym in {"_tgetent", "_tgetstr", "_tgoto", "_tputs"}:
        return "/usr/lib/libncurses.5.4.dylib", "I07-2"
    raise ValueError(f"unassigned: {sym}")


def freeze(dest, tools):
    dest.mkdir()
    names = ["dash", "jq", "four", "spawn", "probe", "jobctl", "c06prog",
             "dispatch_after", "dispatch_timer", "dispatch_read", "dispatch_deadname"]
    files = {name: Path("images", name) for name in names}
    for tool in ("shell_cmds/echo", "file_cmds/ls", "text_cmds/cat"):
        files[Path(tool).name] = tools / "src/external" / tool
    rows = {name: imports(path) for name, path in files.items()}
    hashes = {name: digest(path) for name, path in files.items()}
    dash = read("research/shell-alt/imports.json")
    assert rows["dash"] == sorted((r["symbol"], r["provider"]) for r in dash["imports"])
    assert hashes["dash"] == dash["sha256"]["dash"]
    references = read("integration/rung5/draft/images.json")["inputs"]
    for name in ("echo", "ls", "cat"):
        if references["/bin/" + name] != hashes[name]:
            print(f"{name}: fresh build differs from #430", file=sys.stderr)
    providers = {}
    exports = {}
    libraries = {"libsystem_pthread": "PR #211", "libsystem_malloc": "PR #193",
                 "libdispatch": "PR #235", "libsystem_c": "PR #229",
                 "libSystem.B": "main", "libsystem_kernel": "main",
                 "libsystem_m": "main", "libc06": "main"}
    for stem, status in libraries.items():
        path = Path(stem + ".tbd")
        name, symbols = tbd(path)
        if Path(name).stem != stem:
            raise ValueError(f"unexpected install name in {path}: {name}")
        providers[name] = status
        exports[name] = symbols
        shutil.copyfile(path, dest / path.name)
    assert exports[PREFIX + "libdispatch.dylib"] == set(read("runtime/dispatch/vectors/interfaces.json")["exports"])
    assert set(read("base.json")["exports"]) <= exports[PREFIX + "libdispatch.dylib"]
    with open("research/libsystem-owners/owners.tsv") as f:
        prior = {r["symbol"]: r for r in csv.DictReader(f, delimiter="\t")}
    demand = sorted({sym for group in rows.values() for sym, _ in group})
    owners = {sym: route(sym, prior, exports) for sym in demand}
    meta = dict(v=0, providers=providers, owners=owners, r02=read("base.json")["exports"])
    for file, obj in [("facts", meta), ("inputs", dict(v=0, sha256=hashes, imports=rows))]:
        (dest / (file + ".json")).write_text(json.dumps(obj, sort_keys=True, indent=1) + "\n")


if __name__ == "__main__":
    freeze(Path(sys.argv[1]), Path(sys.argv[2]))
