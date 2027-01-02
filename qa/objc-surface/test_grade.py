"""Replay the pinned failure and ensure each mutation adds its own failure."""
from pathlib import Path
import sys
import subprocess

sys.path.insert(0, str(Path(__file__).resolve().parent))
from grade import exports, grade, read

build = Path("runtime/objc/build")
results = Path("research/objc-link-surface/results")
actual = exports(build / "libobjc.A.dylib")
surface = read(results / "objc-surface.tsv")
symbols = read(results / "symbols.tsv")
if sorted(actual) != (build / "exports.txt").read_text().splitlines():
    sys.exit("export trie differs from R01's llvm-nm inventory")

report, counts, baseline = grade(surface, symbols, actual)
Path("grade.tsv").write_text(report)
if baseline != ["abi _OBJC_CLASS_$_Object absent", "abi _OBJC_METACLASS_$_Object absent"]:
    sys.exit(f"required export drift: {baseline}")
for tier, count in counts.items():
    print(tier, dict(count))
print("R01 FAIL", *baseline, sep="\n")

target = "_objc_msgSend"
cut = actual.copy()
del cut[target]
mutated = [dict(r, kind="data") if r["symbol"] == target else r for r in surface]
for rows, names, reason in [(surface, cut, "absent"), (mutated, actual, "wrong-kind")]:
    failures = grade(rows, symbols, names)[2]
    if failures != baseline + [f"public {target} {reason}"]:
        sys.exit(f"bad control: {failures}")
    print("negative FAIL", failures[-1])

# Give link.py the exact trie keys, including unpaired class names.
# N01-3 parses one quoted symbol per line for its deletion controls.
tbd = """--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '/usr/lib/libobjc.A.dylib'
exports:
  - targets: [ arm64-macos ]
    symbols:
"""
Path("r01.tbd").write_text(tbd + "".join(f"      - '{s}'\n" for s in sorted(actual)) + "...\n")

# Isolate the two ABI gaps from the consumer's unrelated deferrals.
subprocess.run(["llvm-mc", "-triple", "arm64-apple-macosx11", "-filetype=obj",
                Path(__file__).with_name("object.s"), "-o", "object.o"], check=True)
ld = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "14.0", "14.0",
      "object.o", "-o", "probe"]
subprocess.run(ld + [results / "libobjc.tbd"], check=True)
probe = subprocess.run(ld + [build / "libobjc.A.dylib"], capture_output=True, text=True)
errors = sorted(line for line in probe.stderr.splitlines() if "error:" in line)
if probe.returncode != 1 or errors != [
    "ld64.lld: error: undefined symbol: _OBJC_CLASS_$_Object",
    "ld64.lld: error: undefined symbol: _OBJC_METACLASS_$_Object",
]:
    sys.exit(f"unexpected Object probe result: {probe.returncode} {probe.stderr}")
print("Object probe linked with N01-3 only. R01 diagnostics:", *errors, sep="\n")
