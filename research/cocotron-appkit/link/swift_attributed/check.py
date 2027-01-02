# SPDX-License-Identifier: Apache-2.0
"""Compare the shared AttributedString sources with pinned Ghostty imports."""
import argparse
import csv
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path[:0] = [str(HERE.parent), str(ROOT / "integration/ghostty")]
from swift_interface import prepare
import probe

ID = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
SLOTS = (*range(440, 462), 466, 467, 468, 477, 565, 580)
SOURCES = [HERE / "AttributedString.swift", HERE / "Markdown.swift"]


def output(*args):
    return subprocess.check_output(args, text=True).splitlines()


def required(thin):
    data = thin.read_bytes()
    probe.require_equal("Ghostty", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 4", probe.macho.read(data)["dylibs"][3]["name"], ID)
    names = {name for i, (name, ordinal, weak) in enumerate(probe.chained(data))
             if i in SLOTS and ordinal == 4 and weak == (i == 565)}
    with (ROOT / "research/v2-demand/matrix.tsv").open() as f:
        matrix = {r["symbol"] for r in csv.DictReader(f, delimiter="\t")
                  if r["lib"] == ID and r["kind"] == "swift" and "ghostty" in r["app_ids"].split(",")
                  and any(x in r["symbol"] for x in ("AttributedString", "AttributedSubstring",
                                                     "AttributeContainer"))}
    # Only String.init(_characters:) is weak-linked (macOS 14).
    probe.require_equal("slot count", len(names), 28)
    probe.require_equal("matrix", sorted(names), sorted(matrix))
    return names


def host(work, base, url):
    work.mkdir()
    lib = work / "libRichText.so"
    subprocess.run(["swiftc", "-O", "-parse-as-library", "-enable-library-evolution",
                    "-module-name", "RichText", "-D", "TIROL_URL_HOST", "-emit-module",
                    "-emit-module-path", work / "RichText.swiftmodule", "-emit-library",
                    *base, url / "Host.swift", *SOURCES, "-o", lib], check=True)
    client = work / "client"
    cmd = ["swiftc", "-I", work, HERE / "Client.swift", "-o", client]
    result = subprocess.run(cmd, text=True, capture_output=True)
    if not result.returncode or client.exists() or "$s8RichText16AttributedStringV" not in result.stderr:
        raise ValueError("unexpected missing provider: " + result.stderr)
    subprocess.run([*cmd, lib], check=True)
    subprocess.run([client], check=True)


def diagnostic(work, base, url, names):
    target = "arm64-apple-macosx14.0"
    prepare(work, target)
    swift = ["swiftc", "-frontend", "-O", "-target", target, "-I", work,
             "-I", url / "underlying", "-I", HERE / "diagnostic",
             "-disable-implicit-concurrency-module-import",
             "-disable-implicit-string-processing-module-import"]
    provider = [*swift, "-import-underlying-module", "-parse-as-library",
                "-enable-library-evolution", "-module-name", "Foundation", *base]

    def definitions(path):
        return {line.split()[-1] for line in output("llvm-nm", "-gmU", path)
                if "private external" not in line}

    old, obj, ir = work / "old.o", work / "new.o", work / "new.ll"
    subprocess.run([*provider, "-emit-object", "-o", old], check=True)
    probe.require_equal("omitted group", sorted(names & definitions(old)), [])
    for action, dest in [("-emit-object", obj), ("-emit-ir", ir),
                         ("-emit-module", work / "Foundation.swiftmodule")]:
        subprocess.run([*provider, *SOURCES, action, "-o", dest], check=True)
    probe.require_equal("missing provider names", sorted(names - definitions(obj)), [])
    probe.require_equal("lost names", sorted(definitions(old) - definitions(obj)), [])
    client = work / "client.o"
    subprocess.run([*swift, "-module-name", "Consumer", HERE / "Client.swift",
                    "-emit-object", "-o", client], check=True)
    probe.require_equal("missing client imports", sorted(names.difference(
        output("llvm-nm", "-gu", client))), [])
    lines = ir.read_text().splitlines()
    for stem, flags in [
        ("16AttributedStringVyAA", ["swiftcc { ptr, ptr }", "RangeExpression", "swiftself"]),
        ("19AttributedSubstringVy", ["swiftcc void", "AttributedStringKey", "swiftself"]),
        ("24AttributedStringProtocolPAAE", ["sret(", "swiftself"]),
        ("16AttributedStringV8markdown", ["sret(", "swifterror"]),
    ]:
        name, = (n for n in names if stem in n)
        line, = (s for s in lines if s.startswith("define ") and f'@"{name[1:]}"(' in s)
        if not all(flag in line for flag in flags):
            raise ValueError(line)
    print("28 ARM64 definitions and client imports, four ABI checks and omission control passed")


def linked(image, names):
    probe.require_equal("install name", probe.macho.read(image.read_bytes())["id"], ID)
    symbols = {line.split()[1] for line in output("llvm-objdump", "--macho", "--exports-trie", image)
               if line.startswith("0x")}
    probe.require_equal("missing exports", sorted(names - symbols), [])
    print("28 direct exports in linked Foundation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thin", type=Path)
    parser.add_argument("--linked", type=Path)
    parser.add_argument("--localization", type=Path, default=HERE.parent / "swift_foundation/Localization.swift")
    parser.add_argument("--url", type=Path, default=HERE.parent / "swift_url")
    args = parser.parse_args()
    names = required(args.thin)
    if args.linked:
        linked(args.linked, names)
    else:
        base = [args.localization, args.url / "URL.swift"]
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            host(work / "host", base, args.url)
            diagnostic(work, base, args.url, names)
