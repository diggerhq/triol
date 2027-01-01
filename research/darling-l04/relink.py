#!/usr/bin/env python3
"""Replay final Ninja links with both Darling kernel inputs redirected to L04."""
import json
import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from facts import I02, L04, NAMES, TABLE, demand, image, imports


def pins(out):
    src = out / "src/darling"
    git = ["git", "-C", src]
    if subprocess.check_output(git + ["rev-parse", "HEAD"], text=True).strip() != TABLE["darling_rev"]:
        raise ValueError("wrong Darling revision")
    status = subprocess.check_output(git + ["submodule", "status"], text=True)
    lines = [" ".join(s[1:].split()[:2]) for s in status.splitlines()]
    if lines != (I02 / "submodules.lock").read_text().splitlines():
        raise ValueError("I02 submodule drift")


def command(build, target, output, kernel):
    # Ask Ninja for this edge alone. Keep the install name on the left
    # of -dylib_file intact, replacing only the physical path on the right.
    cmd = subprocess.check_output(["ninja", "-t", "commands", "-s", target],
                                  cwd=build, text=True).strip()
    if "\n" in cmd or not cmd:
        raise ValueError(f"expected one link edge for {target}")
    cmd, count = re.subn(r"(?<= -o )\S+", shlex.quote(str(output)), cmd)
    if count != 1:
        raise ValueError(f"unexpected link output for {target}")
    if kernel:
        cmd = re.sub(r"(?<![\w./])(?:[\w.\-]+/|/)*libsystem_kernel(?:_firstpass)?\.dylib\b",
                     lambda m: m[0] if m[0] == L04["INSTALL_NAME"] else shlex.quote(str(kernel)), cmd)
        if ("libsystem_kernel_firstpass.dylib" in cmd or "-lsystem_kernel" in cmd
                or ("libsystem_kernel" in cmd and str(kernel) not in cmd)):
            raise ValueError(f"unhandled kernel input for {target}")
    return cmd


def link(build, name, dest, kernel):
    output = dest / (name + ".dylib")
    cmd = command(build, image(name)["image"], output, kernel)
    with (dest / (name + ".log")).open("w") as log:
        print(cmd, file=log, flush=True)
        result = subprocess.run(cmd, cwd=build, shell=True, stdout=log, stderr=subprocess.STDOUT)
    if result.returncode:
        errors = (dest / (name + ".log")).read_text()
        if not kernel or not re.search(r"Undefined symbols|undefined symbol:", errors):
            raise RuntimeError(f"unexpected link failure: {dest}/{name}.log")
        return False
    if not output.is_file():
        raise ValueError(f"missing link result for {name}")
    return True


def ranked(symbols, counts):
    return [{"symbol": s, "apps": counts.get(s, 0)}
            for s in sorted(symbols, key=lambda s: (-counts.get(s, 0), s))]


def markdown(table):
    lines = ["# I02-1 · arm64 link gaps", "",
             "Counts are distinct E04 apps per symbol. Links are independent.", "",
             "| Dylib | L04 link | Missing kernel imports | Darling private imports |",
             "|---|---|---|---|"]
    for row in table["rows"]:
        def cell(key):
            return "<br>".join(f"`{r['symbol']}` ({r['apps']})" for r in row[key]) or "—"
        lines.append(f"| {row['name']} | {row['link']} | {cell('missing')} | {cell('private')} |")
    return "\n".join(lines) + "\n"


def measure(out, dest, stub=None):
    build = out / "build"
    kernel = L04["build"](str(dest / "l04"), None)
    exports = set(L04["exports_trie"](kernel))
    if not exports:
        raise ValueError("empty L04 export trie")
    if stub:
        # Test-only alternative for ld64.lld, which accepts LLVM TAPI v4.
        kernel = stub
        symbols, = re.findall(r"symbols:\s*\[([^]]+)\]", stub.read_text())
        exports = {s.strip() for s in symbols.split(",")}
    counts = demand()
    base = dest / "baseline"
    base.mkdir()
    rows = []
    for name in NAMES:
        link(build, name, base, None)
        needed, private = imports(base / (name + ".dylib"))
        if (needed, private) != imports(build / image(name)["image"]):
            raise ValueError(f"{name}: control link changed I02 imports")
        linked = link(build, name, dest, kernel)
        if linked:
            after, private = imports(dest / (name + ".dylib"))
            if after - exports:
                raise ValueError(f"{name}: relink retained absent kernel bindings")
        rows.append(dict(name=name, license=image(name)["license"],
                         link="linked" if linked else "failed",
                         missing=ranked(needed - exports, counts), private=ranked(private, counts)))
    return dict(v=0, darling_rev=TABLE["darling_rev"], rows=rows)


if __name__ == "__main__":
    out = Path(sys.argv[1]).resolve()
    pins(out)
    dest = Path(tempfile.mkdtemp(prefix="relink-", dir=out))
    print(dest, flush=True)
    table = measure(out, dest)
    (out / "gaps.json").write_text(json.dumps(table, indent=2) + "\n")
    (out / "GAPS.md").write_text(markdown(table))
