"""Check a process-local CarbonCore file-reference backend against icons.py --files."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.apple_events import CC
from link.check import digest, measure, output
from link.icons import FILE_API
from link.onyx import diagnostic, require, verify

SOURCE = Path(__file__).with_suffix(".c")
HANDLES = {"_sys_name_to_handle", "_sys_handle_to_name"}


def test():
    with tempfile.TemporaryDirectory() as tmp:
        binary = Path(tmp)/"test"
        subprocess.run(["cc", "-Wall", "-Werror", "-pthread", "-DLOCAL_REF_TEST",
                        SOURCE, "-o", binary], check=True)
        subprocess.run([binary], cwd=tmp, check=True)


def build(src, icons, work):
    require("Darling", output("git", "-C", src/"darling", "rev-parse", "HEAD"),
            [measure.load("pins.json")["darling"]["rev"]])
    work.mkdir()
    profile = measure.load("profile.json")
    profile["appkit"]["prefix"] = []
    flags = ["-DDARLING"] + measure.header_map(str(src), str(work), profile)
    obj = work/"local_ref.o"
    subprocess.run(measure.command(str(src), str(work), profile, None, "clang",
                                   str(SOURCE), str(obj), flags), check=True)
    objects = [icons/(unit + ".o") for unit in
               ("MacMemory.cpp", "MacRecordHeap.c", "FileManager.cpp", "Files.cpp")]
    api = set(FILE_API) | {"_NewHandle", "_DisposeHandle", "_GetHandleSize"}
    expected = set()
    for path, units in [(work/"baseline", objects), (work, objects + [obj])]:
        path.mkdir(exist_ok=True)
        info, direct, binds = diagnostic(path, CC, units,
                                         ["-dead_strip", "-exported_symbols_list",
                                          icons/"CarbonCore.api"], ("1", "945"))
        require("exports", direct, api)
        if path != work:
            require("original imports", digest(path/"CarbonCore.flat"),
                    "78d24374acd97badd6782bc180e009a3ed1436e54e1d818122be1ed738041219")
            expected = {n for n, _, _ in binds}
            require("original handles", expected & HANDLES, HANDLES)
        else:
            expected -= HANDLES
        verify(info, binds, expected, [])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("src", "icons", "work"):
        parser.add_argument(field, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    test()
    build(**vars(args))
