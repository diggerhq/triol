"""Host-only, read-only survey of E01 app archives."""
import argparse
import csv
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import plistlib
import struct
import sys
import tempfile
from xml.parsers.expat import ExpatError

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
INPUT = Path(os.getenv("U10_INPUT", ROOT))
DEMAND = INPUT / "research/symbol-demand"
sys.path.insert(0, str(ROOT / "research/v2-targets/tools"))
import acquire
import inventory
import macho


def module(name):
    spec = importlib.util.spec_from_file_location(name, DEMAND / "tools" / (name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


car = module("car")
# Configure a private instance of the predecessor's stub resolver.
calls = module("calls")
BRIDGE = "_$sSS10FoundationE19_bridgeToObjectiveCSo8NSStringCyF"
SHORTCUT = ("_$s10AppIntents0A8ShortcutV6intent7phrases10shortTitle15systemImageName"
            "ACx_SayAA0aC6PhraseVyxGG10Foundation23LocalizedStringResourceVSSYttcAA0A6IntentRzlufC")
calls.OBJC_SELECTORS = (b"imageNamed:",)
calls.SWIFT_IMPORTS = {BRIDGE: "bridge", SHORTCUT: "shortcut"}


def catalogue():
    def rows(path, digest):
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"changed input: {path}")
        return csv.DictReader((s for s in data.decode().splitlines() if not s.startswith("#")), delimiter="\t")

    names = rows(DEMAND / "names.tsv", "fc770f0ac9c896ad7803d0e24e411ade1c9fe9c89a1a8a0ccedf562460b3cae3")
    status = rows(INPUT / "frameworks/AppKit/symbols/names.tsv",
                  "145628a28cc5bd99be76dd7e7a3ba9befd176ecc7217a6aa95a36f775fe721a3")
    return {r["name"] for r in names} - {r["name"] for r in status if r["status"] != "symbol"}


def load_slot(value):
    return value[1] if isinstance(value, tuple) and value[0] == "ld" else None


def sites(img):
    targets, refs, slots = calls.watched(img)
    if not refs and ("swift", "shortcut") not in slots.values():
        return
    start, size, offset = img.sect("__text")
    regs = {}
    for i, (word,) in enumerate(struct.iter_unpack("<I", img.d[offset:offset + size])):
        pc = start + 4 * i
        op = calls.step(word, pc, regs)
        if op is None:
            continue
        if op in (calls.RET, calls.BRANCH):
            regs.clear()
            continue
        kind, detail = (targets.get(op[1], (None, None)) if op[0] == "bl"
                        else slots.get(load_slot(regs.get(op[1])), (None, None)))
        result = None
        if kind == "objc" or (kind == "msgsend" and load_slot(regs.get(1)) in refs):
            receiver = load_slot(regs.get(0))
            if receiver is not None and img.bound(receiver) == "_OBJC_CLASS_$_NSImage":
                yield "NSImage(named:)", pc, calls.objc_string(img, regs.get(2))
        elif detail == "shortcut":
            # Generic intent address, phrases array and indirect shortTitle precede the String.
            yield "AppShortcut", pc, calls.swift_string(img, regs.get(3), regs.get(4))
        elif detail == "bridge":
            result = calls.swift_string(img, regs.get(0), regs.get(1))
        for x in range(19):
            regs.pop(x, None)
        if result:
            regs[0] = ("str", result)


def facets(data):
    blocks, variables = car._bom(data)
    if "FACETKEYS" in variables:
        for key, _ in car._tree(data, blocks, variables["FACETKEYS"]):
            yield key.rstrip(b"\0").decode()


def fields(obj, metadata, pointer="", depth=0):
    """Yield image-bearing fields with RFC 6901 locations."""
    if depth > 64:
        raise ValueError("metadata depth")
    if isinstance(obj, list):
        for i, value in enumerate(obj):
            yield from fields(value, metadata, f"{pointer}/{i}", depth + 1)
    elif isinstance(obj, dict):
        for key, value in obj.items():
            path = pointer + "/" + key.replace("~", "~0").replace("/", "~1")
            if key == "systemImageName" or (not metadata and key.lower().endswith(
                    ("image", "imagename", "symbol", "symbolname", "systemname", "iconname", "iconfile", "icon"))):
                yield path, value
            elif isinstance(value, (list, dict)):
                yield from fields(value, metadata, path, depth + 1)


def scan(root, app, allowed):
    assets = {}
    files = [Path(p) for p in inventory.walk_files(root) if not Path(p).name.startswith("._")]
    for p in files:
        if p.suffix == ".car":
            for name in facets(p.read_bytes()):
                assets.setdefault(name, str(p.relative_to(root)))
        elif p.suffix.lower() in (".png", ".pdf", ".icns", ".tiff", ".jpg", ".svg"):
            assets.setdefault(p.stem.split("@")[0], str(p.relative_to(root)))

    for p in files:
        rel = str(p.relative_to(root))
        meta = p.suffix == ".actionsdata" or (p.suffix in (".json", ".plist") and
                                              any(s.endswith(".appintents") for s in p.parts))
        if meta or p.suffix == ".plist":
            kind = "AppIntents" if meta else ("Info.plist" if p.name == "Info.plist" else "plist")
            data = p.read_bytes()
            try:
                obj = (json.loads(data) if meta and data.lstrip().startswith((b"{", b"["))
                       else plistlib.loads(data))
                for path, value in fields(obj, meta):
                    if not isinstance(value, str):
                        yield "notes", "non-string:" + type(value).__name__, app, kind, rel, path, "-"
                    elif not meta and value in allowed and value in assets and not path.lower().endswith(
                            ("systemimagename", "systemname", "symbol", "symbolname")):
                        yield "custom", value, app, kind, rel, path, assets[value]
                    elif value in allowed:
                        yield "names", value, app, kind, rel, path, "-"
                    elif meta:
                        yield "notes", "outside-catalogue", app, kind, rel, path, value
            except (ValueError, plistlib.InvalidFileException, ExpatError, struct.error, RecursionError) as exc:
                yield "notes", type(exc).__name__, app, kind, rel, "-", "-"
            continue
        with p.open("rb") as f:
            if not macho.is_macho(f.read(8)):
                continue
            f.seek(0)
            data = f.read()
        if b"imageNamed:\0" not in data and SHORTCUT.encode() not in data:
            continue
        try:
            img = calls.Image(data, macho)
        except macho.Reject as exc:
            yield "notes", str(exc), app, "Mach-O", rel, "-", "-"
            continue
        for kind, pc, raw in sites(img):
            site = hex(pc)
            if not raw:
                yield "notes", "unresolved", app, kind, rel, site, "-"
                continue
            name = raw.decode("utf-8")
            asset = assets.get(name) if kind == "NSImage(named:)" else None
            if asset:
                yield "custom", name, app, kind, rel, site, asset
            elif name in allowed:
                yield "names", name, app, kind, rel, site, "-"
            else:
                yield "notes", "outside-catalogue", app, kind, rel, site, name


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cache", default=acquire.default_cache())
    parser.add_argument("--out", type=Path, default=HERE)
    args = parser.parse_args()
    acquire.check_cache(args.cache)
    allowed = catalogue()
    rows = []
    corpus = Path(acquire.CORPUS).read_bytes()
    if hashlib.sha256(corpus).hexdigest() != "3b8b0524658e5a34eaf8e6a61cd1ae1f512723a7cb1a9952f1822a7e1e3f72e3":
        raise ValueError("changed E01 corpus")
    for entry in json.loads(corpus)["apps"]:
        archive = acquire.fetch(entry, args.cache)
        with tempfile.TemporaryDirectory() as tmp:
            inventory.extract(archive, tmp)
            result = list(scan(Path(tmp), entry["id"], allowed))
            rows.extend(result)
            print(entry["id"], len(result), flush=True)
    args.out.mkdir(parents=True, exist_ok=True)
    for table in ("names", "custom", "notes"):
        with (args.out / (table + "-apis.tsv")).open("w", newline="", encoding="utf-8") as f:
            writer = csv.writer(f, delimiter="\t", lineterminator="\n")
            writer.writerow(["reason" if table == "notes" else "name", "app", "source", "file", "site", "detail"])
            writer.writerows(sorted(r[1:] for r in rows if r[0] == table))


if __name__ == "__main__":
    main()
