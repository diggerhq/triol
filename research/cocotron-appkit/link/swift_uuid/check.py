# SPDX-License-Identifier: Apache-2.0
"""Check the UUID subset, or inspect an already linked Darwin Foundation."""
import csv
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
ID = "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation"
PREFIX = "_$s10Foundation4UUIDV"


def demand():
    with (ROOT / "research/v2-demand/matrix.tsv").open() as source:
        names = {r["symbol"] for r in csv.DictReader(source, delimiter="\t")
                 if r["lib"] == ID and r["symbol"].startswith(PREFIX)
                 and "ghostty" in r["app_ids"].split(",")}
    if len(names) != 12:
        raise ValueError(f"unexpected Ghostty demand: {names}")
    return names


def host(out):
    names = {name[1:] for name in demand()}
    lib = out / "libUUIDSubset.so"
    subprocess.run(["swiftc", "-parse-as-library", "-enable-library-evolution", "-O",
                    "-module-name", "Foundation", "-emit-module", "-emit-library",
                    "-emit-module-path", out / "Foundation.swiftmodule", HERE / "UUID.swift",
                    "-o", lib], check=True)
    client = out / "client"
    command = ["swiftc", "-I", out, HERE / "Client.swift", "-o", client]
    missing = subprocess.run(command, capture_output=True, text=True)
    if not missing.returncode or client.exists() or not all(n in missing.stderr for n in names):
        raise ValueError("omission control did not lose all UUID imports\n" + missing.stderr)
    subprocess.run([*command, lib], check=True)
    for image, mode in [(lib, "--defined-only"), (client, "--undefined-only")]:
        symbols = subprocess.check_output(["nm", "-D", "-j", mode, image], text=True).splitlines()
        if names.difference(symbols):
            raise ValueError(f"{image} missing {names.difference(symbols)}")
    subprocess.run([client], check=True)
    print("12/12 ELF provider and client symbols, missing-provider control passed")


def darwin(thin, foundation):
    sys.path.insert(0, str(ROOT / "integration/ghostty"))
    import probe

    data = thin.read_bytes()
    probe.require_equal("slice", hashlib.sha256(data).hexdigest(), probe.PIN["sha256"])
    probe.require_equal("ordinal 4", probe.macho.read(data)["dylibs"][3]["name"], ID)
    names = {s for s, o, weak in probe.chained(data)
             if o == 4 and not weak and s.startswith(PREFIX)}
    probe.require_equal("UUID demand", names, demand())
    probe.require_equal("provider", probe.macho.read(foundation.read_bytes())["id"], ID)
    trie = subprocess.check_output(["llvm-objdump", "--macho", "--exports-trie", foundation], text=True)
    direct = {line.split()[1] for line in trie.splitlines() if line.startswith("0x")}
    probe.require_equal("direct UUID exports", names & direct, names)
    print("12/12 direct exports in supplied Foundation")


if __name__ == "__main__":
    if len(sys.argv) == 1:
        with tempfile.TemporaryDirectory() as tmp:
            host(Path(tmp))
    elif len(sys.argv) == 3:
        darwin(*map(Path, sys.argv[1:]))
    else:
        sys.exit("check.py [GHOSTTY_THIN FOUNDATION]")
