"""Strict shared AX link against the retained L04 object manifests."""

import shlex
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from link.accessibility import API, CHECKIN, HI, LS
from link.appkit import exports
from link.check import AK, digest, probe

LOOKUP = {"__LSCopyAccessibilityPort"}
CLIENT = {
    "_AXUIElement" + x
    for x in ("CreateApplication", "GetTypeID", "GetPid", "CopyAttributeValue")
}
NEW = CLIENT - API


def check(t, root, obj, out):
    out.mkdir()

    def stock(key):
        return root / key[1:]

    def deps(path):
        return [d["name"] for d in probe.macho.read(path.read_bytes())["dylibs"]]

    def link(label, version, args, missing=()):
        path = out / label
        command = [
            "ld64.lld",
            "-arch",
            "arm64",
            "-platform_version",
            "macos",
            *version,
            "-syslibroot",
            root,
            "-Z",
            "-fixup_chains",
            "-no_uuid",
            "-adhoc_codesign",
            "-undefined",
            "error",
            "--error-limit=0",
            *args,
            "-o",
            path,
        ]
        r = subprocess.run(command, check=False, capture_output=True, text=True)
        (out / (label + ".log")).write_text(
            shlex.join(map(str, command)) + "\n" + r.stderr
        )
        errors = [line for line in r.stderr.splitlines() if "error:" in line]
        if r.returncode != int(bool(missing)) or sorted(errors) != sorted(
            "ld64.lld: error: undefined symbol: " + x for x in missing
        ):
            raise RuntimeError(label + "\n" + r.stderr)
        print(label, sorted(missing) if missing else digest(path))
        return path

    def provider(key, extra, label, ls=None, missing=()):
        name = Path(key).name
        folders = ["a599/dbnew", "p601/processes", "access603"]
        if key == HI:
            folders.append("a614/pb")
        items = [
            Path(x)
            for folder in folders
            for x in shlex.split((t / folder / (name + ".inputs")).read_text())
            if x.endswith(".o")
        ]
        items = [
            t / "a617/local" / x.name
            if x.name in ("LaunchServices.c.o", "LaunchServices.cpp.o")
            else x
            for x in items
        ]
        assert len(items) == len(set(items)) == 11
        api = out / (label + ".api")
        names = set(exports(stock(key))) | extra
        api.write_text("".join(x + "\n" for x in sorted(names)))
        libs = [
            ls if ls and x == LS else stock(x)
            for x in deps(stock(key))
            if x != "/usr/lib/libc++abi.dylib"
        ]
        version = "628" if key == HI else "1239.200.12"
        path = link(
            label,
            ["11", "11"],
            [
                "-dylib",
                "-compatibility_version",
                "1",
                "-current_version",
                version,
                "-install_name",
                key,
                *items,
                "-dead_strip",
                "-exported_symbols_list",
                api,
                *libs,
            ],
            missing,
        )
        if not missing:
            assert set(exports(path)) == names and deps(path) == deps(stock(key))
            assert probe.macho.read(path.read_bytes())["id"] == key
            if not extra:
                assert digest(path) == digest(stock(key))
        return path

    def client(label, hi, missing=()):
        return link(
            label,
            ["14", "27"],
            [
                "-ignore_auto_link",
                obj,
                *([hi] if hi else []),
                "-F/System/Library/Frameworks",
                "-framework",
                "AppKit",
                "-framework",
                "Foundation",
                "-framework",
                "ApplicationServices",
                "-framework",
                "CoreFoundation",
                "-L/usr/lib",
                "-lobjc",
                "-lSystem",
            ],
            missing,
        )

    def bindings(path, prefix, target, expected):
        libs = deps(path)
        assert libs.count(target) == 1
        found = set()
        for name, ordinal, weak in probe.chained(path.read_bytes()):
            if name.startswith(prefix):
                assert ordinal > 0 and not weak and libs[ordinal - 1] == target, (
                    name,
                    ordinal,
                )
                found.add(name)
        assert found == expected, found
        print(path.name, "->", Path(target).name, sorted(found))

    assert (
        digest(obj)
        == "162ae399ada014f30b13aa4e2e370ba48c432dc69329eed6d7a53ed0c48d11e6"
    )
    assert (
        digest(stock(AK))
        == "ed84424b3aed09dee59329ed0c7d37db2ff2a17bb3352a8a846b75749b53538e"
    )
    assert (
        digest(stock(LS))
        == "535ba6edb2da65df5ebbb2d49a67fa79bb5accca736f16982a7309b36d03087c"
    )
    assert (
        digest(stock(HI))
        == "9be1b22421085980193f68a8a244393416190ed863cb7c543b63d54e8b7cab8c"
    )
    provider(LS, set(), "baselineLS")
    provider(HI, set(), "baselineHI")
    client("noHI", None, CLIENT)
    client("stockHI", stock(HI), NEW)
    provider(HI, NEW, "noLookup", stock(LS), LOOKUP)
    ls = provider(LS, LOOKUP, "LaunchServices")
    hi = provider(HI, NEW, "HIServices", ls)
    binary = client("probe", hi)
    bindings(stock(AK), "_AX", HI, API)
    bindings(binary, "_AX", HI, CLIENT)
    bindings(
        hi, ("__LSCheckInAccessibility", "__LSCopyAccessibility"), LS, CHECKIN | LOOKUP
    )


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run without optimization so all binding checks execute")
    check(*(Path(x).resolve() for x in sys.argv[1:]))
