"""Measure jq's two-level imports against the C06 protected provider."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TARGET = "jq-1.8.2-macos-arm64"
BUILD = "runtime/libsystem/build-protected.sh"


def run(*args):
    return subprocess.check_output(args, text=True, cwd=ROOT).strip()


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def inspect_jq(tmp):
    pin = json.loads((ROOT / f"qa/external/cases/{TARGET}.json").read_text())["artifact"]
    jq = Path(run("research/targets/acquire.sh", TARGET, tmp))
    require(hashlib.sha256(jq.read_bytes()).hexdigest() == pin["sha256"], "D01 SHA mismatch")
    image = json.loads(run(sys.executable, "-I", "research/targets/tools/machoprobe.py", jq))
    imports = image["chained_fixups"]["imports"]
    require(sorted(i["name"] for i in imports) == sorted(run("llvm-nm", "-ju", jq).splitlines()),
            "chained imports disagree with undefined symbols")
    profile = json.loads((ROOT / f"spec/dynamic/profile/{TARGET}.json").read_text())
    require(profile["sha256"] == pin["sha256"], "C02 target mismatch")
    families = {i["symbol"]: i["family"] for i in profile["imports"]}
    require(set(families) == {i["name"] for i in imports}, "C02 family coverage changed")
    return image, imports, families


def likely_owner(name, family):
    if name in {"_calloc", "_malloc", "_realloc", "_free"}:
        return "L07"
    if name in {"_stat", "_fstat", "_pathconf", "_gettimeofday"}:
        return "L04"
    if family == "memory":
        return "L06-1"
    return {"libm": "L12", "pthread": "L06", "tlv": "L01"}.get(family, "L05")


def resolve(imports, families, exports):
    rows = []
    for index, item in enumerate(imports):
        name = item["name"]
        family = families[name]
        found = name in exports
        rows.append(dict(index=index, symbol=name, lib_ordinal=item["lib_ordinal"],
                         weak=item["weak"], family=family,
                         provider="C04" if found else None,
                         status="exported" if found else "missing",
                         likely_owner=None if found else likely_owner(name, family)))
    return rows


def tbd_exports(path, install_name):
    header, *names = run("llvm-nm", "-gjU", path).splitlines()
    require(header == f"{install_name} (for architecture arm64):", f"unexpected TBD ID: {header}")
    return set(names)


def measure(tmp):
    image, imports, families = inspect_jq(tmp)
    run("sh", BUILD, tmp)
    lib = tmp / "libSystem.B.dylib"
    identity = run("llvm-objdump", "--macho", "--dylib-id", lib).splitlines()[-1]
    # This profile has one dependency and no re-export graph. Fail on drift.
    require([d["path"] for d in image["dylibs"]] == [identity]
            and all(i["lib_ordinal"] == 1 for i in imports), "unexpected jq ordinal or dylib")
    require("LC_REEXPORT_DYLIB" not in run("llvm-objdump", "--macho", "--private-headers", lib),
            "provider now needs re-export traversal")
    exports = set(run("llvm-nm", "-gjU", lib).splitlines())
    rows = resolve(imports, families, exports)

    tbd = tmp / "scratch.tbd"
    run("llvm-readtapi", "--stubify", "--filetype=tbd-v4", lib, "-o", tbd)
    require(tbd_exports(tbd, identity) == exports, "TBD differs from linked exports")
    mutant, count = re.subn(r"\b_strlen\s*,", "", tbd.read_text())
    require(count == 1, "expected one _strlen export")
    tbd.write_text(mutant)
    reduced = tbd_exports(tbd, identity)
    require(reduced == exports - {"_strlen"}, "incorrect TBD mutation")
    changed = resolve(imports, families, reduced)
    diff = [(a["symbol"], a["status"], b["status"]) for a, b in zip(rows, changed) if a != b]
    require(diff == [("_strlen", "exported", "missing")], f"unexpected diff: {diff}")
    print("scratch TBD:", diff)
    missing = sum(r["status"] == "missing" for r in rows)
    return dict(v=0, target=TARGET, sha256=image["sha256"],
                dylibs=[dict(image["dylibs"][0], ordinal=1, provider="C04", build=BUILD)],
                counts=dict(imports=len(rows), exported=len(rows)-missing, missing=missing),
                imports=rows)


def markdown(data):
    lib = data["dylibs"][0]
    counts = data["counts"]
    lines = ["# jq 1.8.2 · macOS arm64", "", f"SHA-256 `{data['sha256']}`", "",
             f"Ordinal 1 loads `{lib['path']}` from C04 (`{BUILD}`).",
             f"Of {counts['imports']} imports, {counts['exported']} are exported and "
             f"{counts['missing']} are missing. See [scope and ownership](README.md).", "",
             "| Index | Ordinal | Symbol | Weak | Family | Status | Provider | Likely owner if missing |",
             "|---:|---:|---|---|---|---|---|---|"]
    for r in data["imports"]:
        lines.append(f"| {r['index']} | {r['lib_ordinal']} | `{r['symbol']}` | "
                     f"{'yes' if r['weak'] else 'no'} | {r['family']} | {r['status']} | "
                     f"{r['provider'] or '—'} | {r['likely_owner'] or '—'} |")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="refresh both snapshots")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        data = measure(Path(tmp))
    print(data["counts"])
    for filename, content in [("closure.json", json.dumps(data, indent=2) + "\n"),
                              ("closure.md", markdown(data))]:
        path = HERE / filename
        if args.write:
            path.write_bytes(content.encode())
        else:
            require(path.read_bytes() == content.encode(), f"stale {filename}, review with --write")


if __name__ == "__main__":
    main()
