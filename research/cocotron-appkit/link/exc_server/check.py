"""Build the ARM64 provider object and test the same decoder with dynamic catchers."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import resource
import signal
import subprocess as sp

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]


def output(*args):
    return sp.check_output(args, text=True)


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def inspect(main, sparkle):
    pins = json.loads((ROOT / "integration/ghostty/baseline.json").read_text())
    for image, key in [(main, "sha256"), (sparkle, "sparkle_sha256")]:
        require(hashlib.sha256(image.read_bytes()).hexdigest() == pins[key], image.name)
        trie = output("llvm-objdump", "--macho", "--exports-trie", image)
        require(len(trie.splitlines()) > 2 and "_catch_exception_raise" not in trie,
                "unexpected exports for " + image.name)
    imports = output("llvm-objdump", "--macho", "--chained-fixups", main)
    require(re.search(r'import\[745\]\s+lib_ordinal = 6 \(libSystem\)\s+'
                      r'weak_import = 0\s+name_offset = \d+ \(_exc_server\)', imports),
            "unexpected exception import")
    print("Ghostty ordinal 6, no catcher exports in main or Sparkle")


def exercise(out, arm):
    flags = ["-O2", "-Wall", "-Wextra", "-Werror", "-Wl,-E"]
    runner = []
    libs = ["-ldl"]
    if arm:
        # Freestanding ELF entry for the cross test. Dynamic lookup and abort
        # still come from the target libc under qemu-user.
        entry = out / "entry.S"
        entry.write_text(".global _start\n_start:\n bl main\n mov x8, #93\n svc #0\n")
        flags += ["--target=aarch64-linux-gnu", "-ffreestanding", "-nostdlib",
                  "-fuse-ld=lld", "-Wl,--dynamic-linker=/lib/ld-linux-aarch64.so.1", entry]
        libs = [arm / "lib/libc.so.6"]
        runner = ["qemu-aarch64", "-L", arm]
    for omit in (0, 2401, 2402, 2403):
        binary = out / ("arm" if arm else "native")
        define = [f"-DOMIT={omit}"] if omit else []
        sp.run(["clang", *flags, *define, HERE / "exc_server.c", HERE / "test.c",
                *libs, "-o", binary], check=True)
        result = sp.run([*runner, binary], timeout=10, stderr=sp.PIPE, text=True)
        require(result.returncode == (-signal.SIGABRT if omit else 0),
                f"{binary} omit={omit} rc={result.returncode} {result.stderr}")
    print(binary.name, "dispatch, malformed requests, errors and 3 missing catchers passed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--arm-glibc", type=Path)
    parser.add_argument("--providers", nargs=2, type=Path, metavar=("DYLD", "LIBC"))
    parser.add_argument("--images", nargs=2, type=Path, metavar=("MAIN", "SPARKLE"))
    args = parser.parse_args()
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    out = args.out.resolve()
    out.mkdir()
    if args.images:
        inspect(*args.images)
    obj = out / "exc_server.o"
    sp.run(["clang", "--target=arm64-apple-macos14", "-O2", "-ffreestanding",
            "-fno-stack-protector", "-fno-unwind-tables", "-fno-asynchronous-unwind-tables",
            "-Wall", "-Wextra", "-Werror", "-c", HERE / "exc_server.c", "-o", obj], check=True)
    require(output("llvm-nm", "-gjU", obj).split() == ["_exc_server"], "unexpected export")
    require(sorted(output("llvm-nm", "-uj", obj).split()) == ["_abort", "_dlsym"],
            "unexpected dependencies")
    # No ambient SDK. A provider-free link must fail on just these dependencies.
    link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14", "14",
            "-dylib", "-Z", "-undefined", "error", "-no_uuid", "-fixup_chains",
            "-adhoc_codesign", "-install_name", "/usr/lib/system/libtirol_exc.dylib",
            obj, "-o", out / "link-probe.dylib"]
    negative = sp.run(link, capture_output=True, text=True)
    require(negative.returncode and
            sorted(re.findall(r"undefined symbol: (\S+)", negative.stderr)) == ["_abort", "_dlsym"],
            negative.stderr)
    if args.providers:
        sp.run([*link, *args.providers], check=True)
        require(output("llvm-nm", "-gjU", out / "link-probe.dylib").split() == ["_exc_server"],
                "unexpected strict link exports")
    exercise(out, None)
    if args.arm_glibc:
        exercise(out, args.arm_glibc.resolve())
    print(hashlib.sha256(obj.read_bytes()).hexdigest(), obj)


if __name__ == "__main__":
    main()
