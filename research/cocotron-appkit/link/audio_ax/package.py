# SPDX-License-Identifier: Apache-2.0
"""Compare split providers with an existing check.py run, in fresh output."""

import runpy
import subprocess as sp
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
root = here.parents[3]
sys.path.insert(0, str(root / "integration/ghostty"))
import probe

driver = runpy.run_path(str(root / "runtime/start/tools/run.py"))
base, out, tstart = (Path(arg).resolve() for arg in sys.argv[1:])
out.mkdir()
audio = "/System/Library/Frameworks/CoreAudio.framework/Versions/A/CoreAudio"
ax = driver["FIX"]
system = driver["LIBSYS"]
names = (here / "exports.txt").read_text().splitlines()
groups = {
    audio: [n for n in names if n.startswith("_AudioObject")],
    ax: [n for n in names if n.startswith("__AX")],
}
if list(map(len, groups.values())) != [6, 4] or len(names) != 10:
    raise ValueError(names)
ld = [
    "ld64.lld",
    "-arch",
    "arm64",
    "-platform_version",
    "macos",
    "14",
    "14",
    "-Z",
    "-undefined",
    "error",
    "--error-limit=0",
    "-adhoc_codesign",
    "-no_uuid",
    "-fixup_chains",
    "-no_function_starts",
    "-no_data_in_code_info",
]


def verify(image, path, expected):
    ids = sp.check_output(
        ["llvm-objdump", "--macho", "--dylib-id", image], text=True
    ).splitlines()[1:]
    trie = sp.check_output(
        ["llvm-objdump", "--macho", "--exports-trie", image], text=True
    )
    if (
        ids != [path]
        or sorted(
            line.split()[1] for line in trie.splitlines() if line.startswith("0x")
        )
        != expected
    ):
        raise ValueError((ids, trie))
    if sp.check_output(["llvm-lipo", "-archs", image], text=True).strip() != "arm64":
        raise ValueError(image)
    symbols = sorted(
        sp.check_output(["llvm-nm", "-gjU", image], text=True).splitlines()
    )
    if symbols != expected:
        raise ValueError((image, symbols))


def bindings(image, providers):
    data = image.read_bytes()
    loads = [item["name"] for item in probe.macho.read(data)["dylibs"]]
    expected = [("_write", loads.index(system) + 1, False)]
    for path, symbols in providers.items():
        expected.extend((symbol, loads.index(path) + 1, False) for symbol in symbols)
    if sorted(loads) != sorted([system, *providers]) or sorted(
        probe.chained(data)
    ) != sorted(expected):
        raise ValueError((loads, probe.chained(data)))


verify(base / Path(ax).name, ax, names)
bindings(base / "client", {ax: names})
images = {system: base / Path(system).name}
for path, symbols in groups.items():
    image = out / path.lstrip("/") if path == audio else out / Path(path).name
    image.parent.mkdir(parents=True, exist_ok=True)
    exports = image.with_suffix(".exports")
    exports.write_text("\n".join(symbols) + "\n")
    sp.run(
        ld
        + [
            "-dylib",
            "-install_name",
            path,
            "-compatibility_version",
            "1",
            "-current_version",
            "1",
            "-dead_strip",
            "-exported_symbols_list",
            exports,
            base / "provider.o",
            "-o",
            image,
        ],
        check=True,
    )
    verify(image, path, symbols)
    images[path] = image
client = out / "client"
link = ld + ["-pagezero_size", "0x4000", base / "client.o", "-o", client]
for path, symbols in groups.items():
    result = sp.run(
        link + [v for k, v in images.items() if k != path],
        check=False,
        capture_output=True,
        text=True,
    )
    (out / ("omit-" + Path(path).name + ".log")).write_text(result.stderr)
    missing = sorted(
        line.split("undefined symbol: ")[1]
        for line in result.stderr.splitlines()
        if "undefined symbol: " in line
    )
    if not result.returncode or missing != symbols:
        raise ValueError(result.stderr)
framework = images[audio].parents[2]
(framework / "CoreAudio").symlink_to("Versions/A/CoreAudio")
sp.run(
    link
    + [images[system], "-F", framework.parent, "-framework", "CoreAudio", images[ax]],
    check=True,
)
bindings(client, groups)
files = {"dyld": str(base / "dyld"), "tstart": str(tstart)}
for label, slides in driver["SLIDES"].items():
    dest = str(out / label)
    rc, result, err = driver["tstart"](
        dest,
        files,
        slides,
        images=[
            (driver["MAIN"], str(client)),
            *((k, str(v)) for k, v in images.items()),
        ],
        extra=[
            "--aliases",
            "--verify-signatures",
            "--slide",
            f"{audio}={slides['fix'] + 0x1000000:#x}",
        ],
    )
    if rc:
        raise RuntimeError((result, err))
    serial = driver["qemu"](dest, str(base / "kernel.elf"), 15)
    (out / (label + ".log")).write_text(serial)
    for log in (serial, (base / (label + ".log")).read_text()):
        if (
            log.count("audio AX passed") != 1
            or "C05 K EXIT status=37 via=libSystem" not in log
            or "el1_traps=0" not in log
        ):
            raise RuntimeError(log)
    print(label, "PASS 6 CoreAudio + 4 AX, exit 37")
