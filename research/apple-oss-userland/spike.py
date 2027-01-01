"""I03 host-only release probes. Never execute fetched code."""
import hashlib
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
LOCK = json.loads((HERE / "sources.json").read_text())
I01 = ROOT / "policy/imports/imports.py"
L04 = ROOT / "runtime/libsystem_kernel/tools/run.py"
LIBC_UNIT = "stdlib/FreeBSD/bsearch.c"
STRINGS = ("memcmp", "strcmp", "strlen", "getenv")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fetch(out):
    for name, pin in LOCK.items():
        for rel, want in pin["files"].items():
            dest = out / "raw" / name / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            url = f"https://raw.githubusercontent.com/apple-oss-distributions/{name}/{pin['revision']}/{rel}"
            subprocess.run(["curl", "-fsS", "--retry", "2", "-o", dest, url], check=True)
            if digest(dest) != want:
                raise ValueError(f"source changed: {name}/{rel}")


def stage(out, name, pin):
    src = out / "raw" / name
    spec = out / (name + ".json")
    spec.write_text(json.dumps(dict(name=name, revision=pin["revision"],
        url=f"https://github.com/apple-oss-distributions/{name}",
        approved_by="Mohamed Habib, docs/decisions.md 2027-01-01 licence policy widened",
        service_use="I03 local compile probe only. Shared licence texts pinned in sources.json.")))
    if name == "launchd":
        shutil.copyfile(out / "raw/libplatform/LICENSE", src / "LICENSE.apache")
    else:
        shutil.copyfile(out / "raw/Libc/APPLE_LICENSE", src / "LICENSE.apsl")
    cmd = [sys.executable, "-IB", I01, "--json", "--root", out, "import", spec, "--source", src]
    result = subprocess.run(cmd, stdout=subprocess.PIPE, text=True)
    (out / (name + ".import.json")).write_text(result.stdout)
    report = json.loads(result.stdout)
    if name == "Libsystem" and any(e["code"] == "APPLE_NON_OPEN_TERMS" and
                                    e["file"] == "init.c" for e in report["errors"]):
        return None
    if name == "Libsystem":
        raise ValueError("expected OSREFERENCE rejection for Libsystem/init.c")
    result.check_returncode()
    return out / "third_party" / name


def check_headers(language):
    search = subprocess.run(["clang", "-target", "arm64-apple-macos14", "-nostdlibinc",
                             "-nostdinc++", "-E", "-v", "-x", language, "-"],
                            input="", capture_output=True, text=True, check=True).stderr
    resource = Path(output("clang", "-print-resource-dir").strip()) / "include"
    paths = search.split("#include <...> search starts here:")[-1].split("End of search list.")[0]
    if [Path(p.strip()).resolve() for p in paths.splitlines() if p.strip()] != [resource.resolve()]:
        raise ValueError("Unexpected host include paths for " + language + ": " + paths)


def check_toolchain():
    for language in ("c", "c++", "objective-c++"):
        check_headers(language)


def build(out):
    out.mkdir()
    versions = [output(tool, "--version").splitlines()[0] for tool in ("clang", "ld64.lld")]
    check_toolchain()
    fetch(out)
    kernel = runpy.run_path(str(L04))["build"](str(out / "l04"), None)
    rows = []
    for name, pin in LOCK.items():
        stage_dir = stage(out, name, pin)
        if not stage_dir:
            rows.append([name, "init.c", "excluded", "APPLE_NON_OPEN_TERMS"])
            continue
        licenses = {f["path"]: f["license"] for f in
                    json.loads((stage_dir / "SPDX.json").read_text())["files"]}
        if name == "CF":
            (out / "headers").mkdir()
            (out / "headers/CoreFoundation").symlink_to(stage_dir, target_is_directory=True)
        for rel in pin["files"]:
            if Path(rel).suffix not in (".c", ".cpp", ".mm"):
                continue
            obj = out / (name + "-" + Path(rel).stem + ".o")
            includes = []
            if name == "CF":
                includes = ["-I", out / "headers"]
            if ((name == "libplatform" and Path(rel).stem in STRINGS) or
                    (name == "Libc" and rel == LIBC_UNIT)):
                includes = ["-I", HERE / "include"]
            cmd = ["clang", "-target", "arm64-apple-macos14", "-ffreestanding",
                   "-fno-builtin", "-fno-stack-protector", "-nostdlibinc", "-nostdinc++",
                   "-ferror-limit=1", "-fblocks", "-O2", "-I", ".",
                   *includes,
                   "-c", rel, "-o", obj]
            result = subprocess.run(cmd, cwd=stage_dir, capture_output=True, text=True)
            obj.with_suffix(".log").write_text(result.stderr)
            status = next((line.split("error: ", 1)[1] for line in result.stderr.splitlines()
                           if "error: " in line), "object" if not result.returncode else "failed")
            rows.append([name, rel, licenses[rel], status])
    objects = [out / f"libplatform-{fn}.o" for fn in STRINGS]
    objects.append(out / "Libc-bsearch.o")
    subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0",
                    "14.0", "-dylib", "-install_name", "@rpath/i03-probe.dylib",
                    "-o", out / "i03-probe.dylib", *objects, "-needed_library", kernel], check=True)
    table = []
    for name, pin in LOCK.items():
        units = [{"source": path, "license": license_id, "result": result}
                 for lib, path, license_id, result in rows if lib == name]
        table.append(dict(name=name, tag=pin["tag"], units=units, build="blocked",
                          loads_on_tirol="blocked", g3_cli="blocked"))
    manifest = dict(v=0, tools=versions, libraries=table, artifacts=artifacts(out))
    (out / "table.json").write_text(json.dumps(manifest, indent=2) + "\n")


def output(*args):
    return subprocess.check_output(args, text=True)


def artifacts(out):
    # Derive the complete input list independently of the reported objects.
    files = {}
    for fn in STRINGS:
        obj = out / f"libplatform-{fn}.o"
        files[obj.name] = (1, ["__simple_getenv" if fn == "getenv" else "__platform_" + fn])
    files["Libc-bsearch.o"] = (1, ["_bsearch", "_bsearch_b"])
    dylib = "i03-probe.dylib"
    files[dylib] = (6, [sym for _, symbols in files.values() for sym in symbols])
    files["l04/libsystem_kernel.dylib"] = (6, ["_getpid"])
    hashes = {}
    for rel, (kind, symbols) in files.items():
        path = out / rel
        if not path.is_file() or path.is_symlink():
            raise ValueError("missing artifact: " + rel)
        header = path.read_bytes()[:16]
        if (header[:8] != bytes.fromhex("cffaedfe0c000001") or
                int.from_bytes(header[8:12], "little") != 0 or
                int.from_bytes(header[12:], "little") != kind):
            raise ValueError("expected thin arm64 Mach-O: " + rel)
        exports = output("llvm-nm", "-gUj", path).splitlines()
        if not set(symbols).issubset(exports):
            raise ValueError("missing exports: " + rel)
        hashes[rel] = digest(path)
    if "/usr/lib/system/libsystem_kernel.dylib " not in output(
            "llvm-objdump", "--macho", "--dylibs-used", out / dylib):
        raise ValueError("missing L04 load command")
    return hashes


def verify(out):
    measured = artifacts(out)
    report = json.loads((out / "table.json").read_text())
    if report["artifacts"] != measured:
        raise ValueError("artifact digest mismatch")
    if report != json.loads((HERE / "table.json").read_text()):
        raise ValueError("release probe differs from recorded evidence")


if __name__ == "__main__":
    action, directory = sys.argv[1:]
    {"build": build, "verify": verify}[action](Path(directory).resolve())
