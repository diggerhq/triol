"""Offline test: original arm64 objects, L04, real ld64.lld and Ninja edges."""
import copy
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from facts import L04, NAMES, image
from relink import markdown, measure
from verify import verify


def fixture(build):
    def compile_c(name, code):
        subprocess.run(["clang", "-target", "arm64-apple-macos14", "-x", "c", "-c",
                        "-", "-o", name + ".o"], cwd=build, input=code, text=True, check=True)

    compile_c("provider", "int close(int x){return x;} void darlingserver_rpc(void){}")
    compile_c("clean", "extern int close(int); int f(void){return close(1);}")
    compile_c("dirty", "extern void darlingserver_rpc(void); void g(void){darlingserver_rpc();}")
    ld = "ld64.lld -arch arm64 -platform_version macos 14 14 -dylib"
    edges = ["rule link", "  command = " + ld + " $in -o $out"]
    for index, name in enumerate(NAMES):
        provider = "libsystem_kernel" + ("_firstpass" if index % 2 else "") + ".dylib"
        if index < 2:
            subprocess.run([*ld.split(), "-install_name", L04["INSTALL_NAME"], "provider.o",
                            "-o", provider], cwd=build, check=True)
        obj = "dirty" if index == 1 else "clean"
        edges.append(f"build {image(name)['image']}: link {obj}.o ./{provider}")
    (build / "build.ninja").write_text("\n".join(edges) + "\n")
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
    fixture(build)
    dest = out / "result"
    table = measure(out, dest)
    clean, dirty = table["rows"][:2]
    assert clean["link"] == "linked" and not clean["missing"]
    assert dirty["link"] == "failed"
    assert dirty["missing"] == dirty["private"] == [{"symbol": "_darlingserver_rpc", "apps": 0}]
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
