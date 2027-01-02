"""Inspect local thin arm64 Mach-O images without loading or executing them."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "integration/ghostty"))
import probe

SYSTEM = "/usr/lib/libSystem.B.dylib"
PROVIDER = "/usr/lib/system/libsystem_sandbox.dylib"
FAST = "/usr/lib/libsandbox.1.dylib"
INIT = "_sandbox_init_with_parameters"
SYSTEM_SHA = "07ec9871955abf4383f62151c0f1f3e3830ab150d4e5fb7e7caedfb2a4655215"
PROVIDER_SHA = "aad0700d1c6536c55a5c58cb3eabe1126d2423e38c833b612e153a5a91993f45"
DIAGNOSTIC = b"Tirol: sandbox policy installation unsupported\0"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def image(path, prefix):
    data = path.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    require(digest.startswith(prefix), f"{path}: unexpected SHA-256 {digest}")
    require(data[:8] == bytes.fromhex("cffaedfe0c000001"), f"{path}: need thin arm64")
    return data


def exports(path):
    text = subprocess.check_output(["llvm-objdump", "--macho", "--exports-trie", path],
                                   text=True)
    rows = {}
    for line in text.splitlines():
        if line.startswith("0x"):
            address, name = line.split(maxsplit=1)
            rows[name] = int(address, 16)
        elif "[re-export]" in line:
            rows[line.strip()] = None
    return rows


def route(web, system, stock, offset):
    libs = probe.macho.read(web)["dylibs"]
    for ordinal, install in [(3, FAST), (45, SYSTEM)]:
        dep = libs[ordinal - 1]
        require((dep["name"], dep["kind"]) == (install, "load"), f"ordinal {ordinal}")
    names = (HERE / "imports.txt").read_text().splitlines()
    expected = [(name, 3, False) for name in names] + [(INIT, 45, False)]
    rows = [row for row in probe.chained(web) if row[0] in names or row[0] == INIT]
    require(sorted(rows) == sorted(expected), f"unexpected chained imports {rows}")
    umbrella = probe.macho.read(system)
    require(umbrella["id"] == SYSTEM, "libSystem install name")
    require([d["kind"] for d in umbrella["dylibs"] if d["name"] == PROVIDER]
            == ["reexport"], "missing system sandbox reexport")
    require(probe.macho.read(stock.read_bytes())["id"] == PROVIDER, "stock install name")
    original = exports(stock)
    require(original.get(INIT) == offset, "stock initializer address")
    return original


def replacement(path, original):
    data = path.read_bytes()
    require(probe.macho.read(data)["id"] == PROVIDER, "replacement install name")
    require(exports(path).keys() == original.keys(), "replacement exports changed")
    require(DIAGNOSTIC in data, "missing unsupported diagnostic")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("webkit", "libsystem", "stock"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--replacement", type=Path)
    args = parser.parse_args()
    web = image(args.webkit, "7384a7c3")
    system = image(args.libsystem, SYSTEM_SHA)
    image(args.stock, PROVIDER_SHA)
    original = route(web, system, args.stock, 0x788c)
    print("PASS stock route: strong 45 -> libSystem -> libsystem_sandbox +0x788c; seven at 3")
    if args.replacement:
        replacement(args.replacement, original)
        print("PASS replacement install name, export inventory and diagnostic")
