"""Derive SDK-free text interfaces from the two actual guest providers."""
from pathlib import Path
import subprocess
import sys

out = Path(sys.argv[1])


def symbols(file, flags):
    return set(subprocess.check_output(["llvm-nm", flags, out / file], text=True).splitlines())


def interface(name, exports, filename):
    path = out / filename
    path.write_text(f"""--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: /usr/lib/{name}.dylib
exports:
  - targets: [ arm64-macos ]
    symbols: [ {', '.join(sorted(exports))} ]
...
""")
    return path


need = symbols("good.o", "-uj")
objc = need & symbols("libobjc.A.dylib", "-gUj")
system = need & symbols("libSystem.B.dylib", "-gUj")
assert {"_objc_msgSend", "_objc_autoreleasePoolPush", "_objc_autoreleasePoolPop",
        "_class_conformsToProtocol"} <= objc
assert system == {"_printf"}
lib = interface("libobjc.A", objc, "objc.tbd")
syslib = interface("libSystem.B", system, "system.tbd")
# Relink the same objects with dispatch hidden from consumers.
bad = out / "missing.dylib"
subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0",
                "14.0", "-dylib", "-install_name", "/usr/lib/libobjc.A.dylib",
                "-undefined", "dynamic_lookup", "-unexported_symbol", "_objc_msgSend",
                "-o", bad, *sorted((out / "obj").glob("*.o"))], check=True)
assert objc - symbols(bad, "-gUj") == {"_objc_msgSend"}
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
      "-no_uuid", "-no_adhoc_codesign", "-pagezero_size", "0x4000", "-fixup_chains"]
for variant, method in [("good", "greeting"), ("wrong", "otherGreeting")]:
    obj = out / (variant + ".o")
    subprocess.run([*ld, "-o", out / variant, obj, lib, syslib], check=True)
    assert f"-[Messenger(Local) {method}]" in symbols(variant, "-j")
    assert symbols(variant, "-uj") == need

negative = subprocess.run([*ld, "-o", out / "missing", out / "good.o", bad, syslib],
                          text=True, stderr=subprocess.PIPE)
if not negative.returncode or "undefined symbol: _objc_msgSend" not in negative.stderr:
    sys.exit("unexpected missing-export result: " + negative.stderr)
print(negative.stderr)
