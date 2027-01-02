"""Compare the unmodified 79-unit diagnostic with the extra gray constructor."""
from pathlib import Path
import argparse
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.check import digest, inspect, measure, output, probe

CG = "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics"
GRAY = "_CGColorCreateGenericGrayGamma2_2"
BASE = "96b21bf55d180a0f5c365b7e90615e0de2e05d9e6423a3fb3457bc2e1defff1c"


def run(src, baseline, work, thin):
    probe.require_equal("original", digest(baseline/"CoreGraphics"), BASE)
    probe.require_equal("Ghostty", digest(thin), probe.PIN["sha256"])
    arm = thin.read_bytes()
    probe.require_equal("ordinal 13", probe.macho.read(arm)["dylibs"][12]["name"], CG)
    required = {n for n, o, w in probe.chained(arm) if o == 13 and not w}
    work.mkdir()
    root = src/"darling-cocotron/CoreGraphics"
    probe.require_equal("Cocotron", output("git", "-C", root, "rev-parse", "HEAD"),
                        [measure.load("pins.json")["repos"]["darling-cocotron"]["rev"]])
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = ["CoreFoundation/CoreFoundation.h"]
    obj = work/"gray.o"
    flags = ["-DDARLING", "-I" + str(root/"include")]
    cmd = measure.command(str(src), str(work), profile, None, "clang", str(HERE/"gray.c"),
                          str(obj), flags)
    subprocess.run(cmd + ["-Werror=implicit-function-declaration"], check=True)
    objects = sorted(baseline.rglob("*.o"))
    probe.require_equal("baseline objects", len(objects), 79)
    link = ["ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11", "11",
            "-dylib", "-fixup_chains", "-no_uuid", "-adhoc_codesign", "-install_name", CG,
            "-compatibility_version", "64", "-current_version", "1070.22", *objects]
    # Reproduce the unmodified diagnostic from these exact input objects.
    original = work/"CoreGraphics"
    subprocess.run(link + ["-undefined", "dynamic_lookup", "-o", original], check=True)
    probe.require_equal("relink", digest(original), BASE)
    _, before, imports = inspect(original, CG)
    variant = work/"gray"/"CoreGraphics"
    variant.parent.mkdir()
    subprocess.run(link + [obj, "-undefined", "dynamic_lookup", "-o", variant], check=True)
    _, after, new_imports = inspect(variant, CG)
    probe.require_equal("exports", after, before | {GRAY})
    probe.require_equal("imports", sorted(new_imports), sorted(imports))
    probe.require_equal("Ghostty gain", (required & after) - before, {GRAY})
    probe.require_equal("Ghostty coverage", (len(required), len(required & after)), (53, 49))
    print("PASS 49/53 Ghostty names, unchanged dependencies. Diagnostic only.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("src", "baseline", "work", "thin"):
        parser.add_argument(name, type=lambda x: Path(x).resolve())
    run(**vars(parser.parse_args()))
