"""Verify the retained providers and direct ARM64 bindings without a WebKit build."""
from pathlib import Path
import subprocess
import sys

from prepare import LS, HI, CC, AX

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from link.accessibility import LS as launch, HI as services
from link.appkit import exports
from link.check import probe, digest

carbon = launch.replace("LaunchServices", "CarbonCore")
marker = "/usr/lib/libTirolAXMarkers.dylib"


def client(out, names):
    asm = ".data\n.p2align 3\n" + "".join(f'.quad "{x}"\n' for x in sorted(names))
    obj = out / "imports.o"
    subprocess.run(["clang", "-target", "arm64-apple-macos14", "-x", "assembler",
                    "-c", "-", "-o", obj], input=asm, text=True, check=True)
    return obj


def check(ls, hi, cc, root, out, suspend=False):
    out.mkdir()
    providers = {launch: (ls, LS), services: (hi, HI + ("\n" + AX if suspend else "")), carbon: (cc, CC)}
    expected = {}
    images = []
    for install, (old, additions) in providers.items():
        new = root / install[1:]
        images.append(new)
        for image in (old, new):
            info = probe.macho.read(image.read_bytes())
            assert info["id"] == install and info["signature"]["kind"] == "linker-signed"
            if install == services:
                assert [x["name"] for x in info["dylibs"]].count(marker) == 1
        if install == launch:
            assert digest(old).startswith("ce70f304") and len(exports(old)) == 43
        if install == services:
            assert digest(old).startswith("bb2633f9") and len(exports(old)) == 28
        names = set(additions.splitlines())
        assert not names.intersection(exports(old))
        assert exports(new) == exports(old) | names, exports(new) ^ (exports(old) | names)
        expected.update(dict.fromkeys(names, install))
    assert len(expected) == 13 + suspend
    obj = client(out, expected)
    for n in range(4):
        libs = images.copy()
        missing = set()
        if n < 3:
            install = list(providers)[n]
            libs[n] = providers[install][0]
            missing = {x for x in expected if expected[x] == install}
        path = out / f"client{n}.dylib"
        result = subprocess.run(["ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                                 "14", "14", "-syslibroot", root, "-Z", "-dylib", "-fixup_chains",
                                 "-adhoc_codesign", "-undefined", "error", "--error-limit=0",
                                 "-o", path, obj, *libs, root / "usr/lib/libSystem.B.dylib"],
                                capture_output=True, text=True)
        errors = [line for line in result.stderr.splitlines() if "error:" in line]
        assert result.returncode == int(bool(missing)), result.stderr
        assert sorted(errors) == sorted("ld64.lld: error: undefined symbol: " + x for x in missing), result.stderr
        if missing:
            continue
        data = path.read_bytes()
        deps = probe.macho.read(data)["dylibs"]
        found = set()
        for name, ordinal, weak in probe.chained(data):
            if name in expected:
                assert not weak and ordinal > 0 and deps[ordinal-1]["name"] == expected[name]
                found.add(name)
        assert found == set(expected)
        print(len(found), "strong imports, three omission controls passed")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) not in (6, 7) or (len(sys.argv) == 7 and sys.argv[6] != "--ax"):
        sys.exit("sdk.py BASE_LS BASE_HI BASE_CC SDK FRESH [--ax] (without -O)")
    check(*(Path(x).resolve() for x in sys.argv[1:6]), suspend=len(sys.argv) == 7)
