#!/usr/bin/env python3
"""Replay final Ninja links with both Darling kernel inputs redirected to L04."""
import hashlib
import json
import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from facts import I02, L04, MATRIX, NAMES, TABLE, demand, image, imports


def pins(out):
    src = out / "src/darling"
    git = ["git", "-C", src]
    if subprocess.check_output(git + ["rev-parse", "HEAD"], text=True).strip() != TABLE["darling_rev"]:
        raise ValueError("wrong Darling revision")
    status = subprocess.check_output(git + ["submodule", "status"], text=True)
    lines = [" ".join(s[1:].split()[:2]) for s in status.splitlines()]
    if lines != (I02 / "submodules.lock").read_text().splitlines():
        raise ValueError("I02 submodule drift")


def edges(build, targets):
    """Read the graph once. Drop CMake post-link signing and interface writes."""
    lines = subprocess.check_output(["ninja", "-t", "commands", "-s", *targets],
                                    cwd=build, text=True).splitlines()
    result = {}
    for line in lines:
        # No shell replay. Only the driver command with the actual -o target.
        driver, = (shlex.split(part) for part in line.split(" && ") if " -o " in part)
        target = driver[driver.index("-o") + 1]
        if target not in targets or target in result:
            raise ValueError(f"unexpected Ninja output: {target}")
        result[target] = driver
    if set(targets) != result.keys():
        raise ValueError("missing link edge")
    return result


def command(driver, output, kernel):
    args = driver.copy()
    args[args.index("-o") + 1] = str(output)
    if kernel:
        # Preserve the install name to the left of -dylib_file's colon.
        path = re.compile(r"(^|[:,])(?:[^,:]*/)?libsystem_kernel(?:_firstpass)?\.dylib$")
        def redirect(match):
            if match[0][len(match[1]):] == L04["INSTALL_NAME"]:
                return match[0]
            return match[1] + str(kernel)
        args = [path.sub(redirect, arg) for arg in args]
        if (not any(arg.endswith(str(kernel)) for arg in args)
                or any("libsystem_kernel_firstpass.dylib" in arg or "-lsystem_kernel" in arg
                       for arg in args)):
            raise ValueError(f"unhandled kernel input for {output}")
    return args


def link(build, driver, name, dest, kernel):
    output = dest / (name + ".dylib")
    cmd = command(driver, output, kernel)
    with (dest / (name + ".log")).open("w") as log:
        print(shlex.join(cmd), file=log, flush=True)
        result = subprocess.run(cmd, cwd=build, stdout=log, stderr=subprocess.STDOUT)
    if result.returncode:
        errors = (dest / (name + ".log")).read_text()
        if not kernel or not re.search(r"Undefined symbols|undefined symbol:", errors):
            raise RuntimeError(f"unexpected link failure: {dest}/{name}.log")
        return False
    if not output.is_file():
        raise ValueError(f"missing link result for {name}")
    return True


def unresolved(log):
    # cctools ld64 and the offline test linker (ld64.lld), respectively.
    errors = log.read_text()
    names = set(re.findall(r'^  "([^"]+)", referenced from:', errors, re.M))
    names.update(re.findall(r"^ld64.lld: error: undefined symbol: (\S+)", errors, re.M))
    if not names:
        raise ValueError(f"no symbol diagnostics in {log}")
    return names


def kernel_gaps(build, control, needed, exports, log):
    missing = needed - exports
    reported = unresolved(log)
    # Re-exporting umbrellas can bind their own imports to SELF. Confirm
    # any extra diagnostic against both the control and the old provider.
    if reported - missing:
        provider = build / image("libsystem_kernel")["image"]
        old = set(subprocess.check_output(["llvm-nm", "-gUj", provider], text=True).split())
        refs = set(subprocess.check_output(["llvm-nm", "-uj", control], text=True).split())
        missing.update((reported & old & refs) - exports)
    if reported != missing:
        raise ValueError(f"{log}: unexplained link/import differences {reported ^ missing}")
    return missing


def ranked(symbols, counts):
    return [{"symbol": s, "apps": counts.get(s, 0)}
            for s in sorted(symbols, key=lambda s: (-counts.get(s, 0), s))]


def markdown(table):
    lines = ["# I02-1 · arm64 link gaps", "",
             f"Darling `{table['darling_rev'][:12]}` · {table['l04_exports']} L04 exports. "
             "Each link keeps the other I02 inputs fixed.", "",
             "| Dylib | L04 link | Kernel gaps | Private imports |",
             "|---|---|---:|---:|"]
    for r in table["rows"]:
        lines.append(f"| {r['name']} | {r['link']} | {len(r['missing'])} | {len(r['private'])} |")
    lines += ["", "## Ranked imports", "",
              "The Apps column counts distinct E04 applications by exact name. "
              "Private imports can also be kernel gaps. Failed links use the control image. "
              "Flat lookups have no kernel ordinal.", ""]
    for r in table["rows"]:
        if not (r["missing"] or r["private"]):
            continue
        lines.extend([f"### {r['name']}", "", "| Category | Apps | Symbol |", "|---|---:|---|"])
        for key, label in [("missing", "Kernel gap"), ("private", "Private")]:
            for entry in r[key]:
                lines.append(f"| {label} | {entry['apps']} | `{entry['symbol']}` |")
        lines.append("")
    return "\n".join(lines)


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
    drivers = edges(build, [image(n)["image"] for n in NAMES])
    rows = []
    for name in NAMES:
        driver = drivers[image(name)["image"]]
        link(build, driver, name, base, None)
        needed, private = imports(base / (name + ".dylib"))
        if (needed, private) != imports(build / image(name)["image"]):
            raise ValueError(f"{name}: control link changed I02 imports")
        linked = link(build, driver, name, dest, kernel)
        missing = needed - exports
        if not linked:
            missing = kernel_gaps(build, base / (name + ".dylib"), needed, exports,
                                  dest / (name + ".log"))
        else:
            after, private = imports(dest / (name + ".dylib"))
            if after - exports:
                raise ValueError(f"{name}: relink retained absent kernel bindings")
        status = "linked" if linked else "failed"
        if linked and "-Wl,-flat_namespace" in driver:
            status = "linked (flat)"
        rows.append(dict(name=name, image=image(name)["image"], license=image(name)["license"],
                         link=status,
                         missing=ranked(missing, counts), private=ranked(private, counts)))
    return dict(v=0, darling_rev=TABLE["darling_rev"], l04_exports=len(exports),
                e04_sha256=hashlib.sha256(MATRIX.read_bytes()).hexdigest(), rows=rows)


if __name__ == "__main__":
    out = Path(sys.argv[1]).resolve()
    pins(out)
    dest = Path(tempfile.mkdtemp(prefix="relink-", dir=out))
    print(dest, flush=True)
    table = measure(out, dest)
    (out / "gaps.json").write_text(json.dumps(table, indent=2) + "\n")
    (out / "GAPS.md").write_text(markdown(table))
