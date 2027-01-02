"""Cross-link matched clients and attempt A12 planning with the real C04 provider."""
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HERE / "tools"))
import build
import gen_tbd
from check_abi import exports


def run(*args):
    return subprocess.check_output(args, text=True)


def encoding(image):
    addr = re.search(r"^([0-9a-f]+) T _bridge$", run("llvm-nm", image), re.M)
    offset = int(addr[1], 16) - 0x100000000
    info = run("llvm-objdump", "--macho", "--unwind-info", image)
    match = re.search(rf"function offset=0x{offset:08x}, encoding.*?=(0x[0-9a-f]+)", info)
    return int(match[1], 16)


def stub_load(exe, libs, system):
    """Test-only two-level name resolution. No relocation or execution."""
    providers = {"libc++": exports(libs / "libc++.1.dylib")[0],
                 "libc++abi": exports(libs / "libc++abi.dylib")[0],
                 "libSystem": system}
    for image in [exe, *(libs / Path(m["install"]).name for m in build.LIBS.values())]:
        for line in run("llvm-nm", "-mu", image).splitlines():
            if not line.strip():
                continue
            match = re.search(r"(\S+) \(from (\S+)\)$", line)
            if not match:
                sys.exit(f"unrecognized import: {line}")
            symbol, provider = match.groups()
            if symbol not in providers[provider]:
                raise LookupError(provider, symbol)


def main(out):
    src = out / "third_party/llvm-runtimes"
    libs = out / "lib"
    inputs = HERE / "config/libsystem-imports.txt"
    imports = set()
    for meta in build.LIBS.values():
        nm = run("llvm-nm", "-mu", libs / Path(meta["install"]).name)
        imports.update(re.findall(r"(\S+) \(from libSystem\)", nm))
    expected = {s for s in inputs.read_text().splitlines() if s and not s.startswith("#")}
    if imports != expected:
        sys.exit(f"libSystem import drift: {sorted(imports ^ expected)}")
    print(f"PASS {len(imports)} libSystem imports")
    # pthread_create is called by the thread constructor in the client header.
    listing = out / "client.txt"
    listing.write_text(inputs.read_text() + "\n_pthread_create\n")
    stub = out / "client.tbd"
    gen_tbd.write(listing, stub, build.LIBSYSTEM)
    cc = ["clang", "--target=" + build.TARGET, "-c"]
    ld = ["ld64.lld", "-arch", "arm64", *build.PLATFORM, "-no_uuid", "-no_adhoc_codesign"]
    run(*cc, "-std=c++17", "-nostdinc", "-isystem", HERE / "config/libcxx",
        "-isystem", out / "tirol-gen", "-isystem", src / "libcxx/include",
        "-isystem", HERE / "include", "-isystem", build.resource_include(),
        HERE / "tests/probe.cpp", "-o", out / "probe.o")
    run(*cc, HERE.parent / "libsystem/src/libsystem.S", "-o", out / "system.o")
    provider = out / "libSystem.B.dylib"
    run(*ld, "-dylib", "-install_name", build.LIBSYSTEM, out / "system.o", "-o", provider)
    run("cargo", "build", "--offline", "--locked", "--manifest-path",
        HERE.parent / "plan/Cargo.toml", "--bin", "tplan", "--target-dir", out / "target")
    images = {m["install"]: libs / Path(m["install"]).name for m in build.LIBS.values()}
    images[build.LIBSYSTEM] = provider
    for case, flags in [("positive", []), ("negative", ["-DNO_UNWIND"])]:
        obj = out / (case + ".o")
        exe = out / case
        run(*cc, *flags, HERE / "tests/bridge.S", "-o", obj)
        run(*ld, "-fixup_chains", out / "probe.o", obj, libs / "libc++.1.dylib",
            "-L" + str(libs), stub, "-o", exe)
        # The proposed libSystem umbrella re-exports the two lower runtimes.
        umbrella = exports(libs / "libunwind.dylib")[0] | exports(libs / "libcompiler_rt.dylib")[0]
        system = {sym for sym in imports if not sym.startswith("__Unwind_") and sym != "___divti3"}
        system |= umbrella
        try:
            stub_load(exe, libs, system)
        except LookupError as missing:
            if missing.args != ("libSystem", "_pthread_create"):
                raise
        else:
            sys.exit("missing pthread_create went undetected")
        stub_load(exe, libs, system | {"_pthread_create"})
        print("PASS test-only resolution and missing pthread_create control")
        code = encoding(exe)
        if (flags and code != 0) or (not flags and code >> 24 != 3):
            sys.exit(f"wrong bridge encoding {code:#x}")
        print(f"PASS {case} bridge={code:#x} sha256={build.sha256(exe)}")
        plan(out, case, exe, images)

    run(*cc, HERE / "tests/weak.c", "-o", out / "weak.o")
    run(*ld, "-fixup_chains", out / "weak.o", provider, "-o", out / "weak")
    plan(out, "weak", out / "weak", {build.LIBSYSTEM: provider})


def plan(out, case, exe, images):
    main = "/bin/weak" if case == "weak" else "/bin/probe"
    args = [out / "target/debug/tplan", "--main", main, "--image", f"{main}={exe}"]
    for i, (name, path) in enumerate(images.items(), 1):
        args += ["--image", f"{name}={path}", "--slide", f"{name}={i * 0x10000000:#x}"]
    result = subprocess.run(args, text=True, stdout=subprocess.PIPE)
    report = json.loads(result.stdout)
    (out / (case + ".json")).write_text(result.stdout)
    print(case, "A12", result.returncode, str(report)[:250])
    if result.returncode == 0 and report.get("status") == "ok":
        return
    expected = {"v": 0, "status": "unsupported", "reason": "weak_definition_coalescing",
                "image": main, "detail": ""}
    if result.returncode != 2 or report != expected:
        sys.exit("unexpected planner result")
    print("BLOCKED before guest launch")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
