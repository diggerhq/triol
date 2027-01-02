"""Offline test: original arm64 objects, L04, real ld64.lld and Ninja edges."""
import copy
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from facts import L04, NAMES, demand, image
from relink import command, edges, kernel_gaps, markdown, measure, ranked
from verify import verify


def fixture(build):
    def compile_c(name, code):
        subprocess.run(["clang", "-target", "arm64-apple-macos14", "-x", "c", "-c",
                        "-", "-o", name + ".o"], cwd=build, input=code, text=True, check=True)

    compile_c("provider", "int close(int x){return x;} void darlingserver_rpc(void){}")
    compile_c("clean", "extern int close(int); int f(void){return close(1);}")
    compile_c("dirty", "extern void darlingserver_rpc(void); void g(void){darlingserver_rpc();}")
    ld = "ld64.lld -arch arm64 -platform_version macos 14 14 -dylib"
    rules = ["rule link", "  command = " + ld + " $in -o $out"]
    for index, name in enumerate(NAMES):
        provider = "libsystem_kernel" + ("_firstpass" if index % 2 else "") + ".dylib"
        if index < 2:
            subprocess.run([*ld.split(), "-install_name", L04["INSTALL_NAME"], "provider.o",
                            "-o", provider], cwd=build, check=True)
        obj = "dirty" if index == 1 else "clean"
        rules.append(f"build {image(name)['image']}: link {obj}.o ./{provider}")
    # Exercise the path grammar used by Darling's indirect mapping and reexport.
    rules.extend(["rule indirect", "  command = clang -Wl,-dylib_file," + L04["INSTALL_NAME"] +
                  ":/out/build/libsystem_kernel_firstpass.dylib "
                  "-Wl,-reexport_library -Wl,/out/build/libsystem_kernel.dylib -o $out",
                  "build mapping: indirect", "default " + " ".join(image(n)["image"] for n in NAMES)])
    (build / "build.ninja").write_text("\n".join(rules) + "\n")
    cmd = " ".join(command(edges(build, ["mapping"])["mapping"], "/scratch/output", "/scratch/L04.dylib"))
    assert cmd.count("/scratch/L04.dylib") == 2 and L04["INSTALL_NAME"] + ":" in cmd
    subprocess.run(["ninja", "-j2"], cwd=build, check=True, stdout=subprocess.PIPE)


def reject(out, table, stub=None):
    try:
        verify(out, table, markdown(table), stub=stub)
    except ValueError as error:
        if "expected {" not in str(error):
            raise
        print("PASS rejected", str(error).split(":")[0])
    else:
        raise AssertionError("accepted false clean report")


with tempfile.TemporaryDirectory() as scratch:
    out = Path(scratch)
    build = out / "build"
    build.mkdir()
    assert ranked({"_close", "_darlingserver_rpc"}, demand()) == [
        {"symbol": "_close", "apps": 29}, {"symbol": "_darlingserver_rpc", "apps": 0}]
    fixture(build)
    dest = out / "result"
    table = measure(out, dest)
    clean, dirty = table["rows"][:2]
    assert clean["link"] == "linked" and not clean["missing"]
    assert dirty["link"] == "failed"
    assert len(table["rows"]) == 11
    assert dirty["missing"] == dirty["private"] == [{"symbol": "_darlingserver_rpc", "apps": 0}]
    # Simulate a SELF import on an umbrella: no provider ordinal, but
    # the original provider, control import and ld64 diagnostic all agree.
    original = build / image("libsystem_kernel")["image"]
    original.parent.mkdir(parents=True)
    original.symlink_to(build / "libsystem_kernel.dylib")
    diagnostic = out / "umbrella.log"
    diagnostic.write_text('  "_darlingserver_rpc", referenced from:\n')
    control = dest / "baseline/libsystem_pthread.dylib"
    assert kernel_gaps(build, control, set(), {"_close"}, diagnostic) == {"_darlingserver_rpc"}
    verify(out, table, markdown(table))
    altered = copy.deepcopy(table)
    altered["rows"][1]["private"].clear()
    reject(out, altered)
    stub = out / "kernel.tbd"
    subprocess.run(["llvm-readtapi", "--stubify", "--filetype=tbd-v4",
                    dest / "l04/libsystem_kernel.dylib", "-o", stub], check=True)
    verify(out, table, markdown(table), stub=stub)
    text = stub.read_text()
    assert text.count(" _close,") == 1
    stub.write_text(text.replace(" _close,", ""))
    reject(out, table, stub)
    print("PASS original arm64 link controls")
