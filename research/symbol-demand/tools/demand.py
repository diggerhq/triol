"""U10-4-2: SF Symbol name demand across the pinned E01 corpus.

Usage (from research/symbol-demand):
  python3 -I tools/demand.py [--cache DIR] [--out DIR] [--disable EXTRACTOR]... [app-id ...]
      fetch (or reuse) every pinned E01 archive, verify its sha256, extract it
      to a temp dir, scan it and write names.tsv, apps.tsv and custom.tsv to
      --out (default: this directory).
  python3 -I tools/demand.py --check
      regenerate into a temp dir and require byte equality with the committed
      tables (DRIFT <file> otherwise).
  python3 -I tools/demand.py fixture [--disable EXTRACTOR]...
      plant the fixture app, scan it and require both planted names
      (MISSING <name> (<kind>) otherwise, exit 1).

Extractors (what --disable takes): nib (compiled nibs and storyboards),
calls (arm64 call sites: objc-call and swiftui-call), car (asset catalogs).

Source kinds in the tables: storyboard, nib, objc-call, swiftui-call. Custom
symbol sets from asset catalogs are app-provided, not system demand, and go to
custom.tsv only.
"""
import collections
import json
import os
import shutil
import struct
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
E01 = os.path.join(os.path.dirname(ROOT), "v2-targets", "tools")
sys.path.insert(0, HERE)
sys.path.insert(0, E01)

import acquire  # noqa: E402  E01: corpus pins, cache, sha256
import calls  # noqa: E402
import car  # noqa: E402
import fixture  # noqa: E402
import inventory  # noqa: E402  E01: extract, walk_files
import macho  # noqa: E402  E01: Mach-O slices, chained fixups
import nib  # noqa: E402

EXTRACTORS = ("nib", "calls", "car")
KINDS = ("storyboard", "nib", "objc-call", "swiftui-call")
TABLES = ("names.tsv", "apps.tsv", "custom.tsv")
MARKERS = (b"imageWithSystemSymbolName", b"systemName")


def scan_tree(root, disable=()):
    """Scan every regular file under root (symlinks not followed)."""
    res = {"names": collections.defaultdict(set), "dynamic": collections.Counter(),
           "custom": set(), "unreadable": []}
    for path in inventory.walk_files(root):
        rel = os.path.relpath(path, root).replace(os.sep, "/")
        if os.path.basename(rel).startswith("._"):
            continue  # AppleDouble metadata from zip tools, not the file itself
        if "nib" not in disable and nib.is_nib_path(rel):
            with open(path, "rb") as f:
                data = f.read()
            try:
                for n in nib.names(data):
                    res["names"][n].add(nib.kind(rel))
            except nib.NibError as e:
                res["unreadable"].append(f"{rel}: {e}")
            continue
        if "car" not in disable and rel.endswith(".car"):
            with open(path, "rb") as f:
                data = f.read()
            try:
                for n in car.symbol_sets(data):
                    res["custom"].add((n, rel))
            except (ValueError, IndexError, KeyError, struct.error) as e:
                res["unreadable"].append(f"{rel}: {e}")
            continue
        if "calls" in disable:
            continue
        with open(path, "rb") as f:
            head = f.read(8)
            if not macho.is_macho(head):
                continue
            data = head + f.read()
        if not any(m in data for m in MARKERS):
            continue
        try:
            img = calls.Image(data, macho)
        except macho.Reject:
            continue  # no arm64 slice: nothing this scan reads
        except (ValueError, IndexError, struct.error) as e:
            res["unreadable"].append(f"{rel}: {e}")
            continue
        for kind, name in calls.scan_image(img):
            if name:
                res["names"][name].add(kind)
            else:
                res["dynamic"][kind] += 1
    return res


def scan_archive(entry, archive, disable=()):
    acquire.verify(entry, archive)
    tmp = tempfile.mkdtemp(prefix=f"u10-4-2-{entry['id']}-")
    try:
        inventory.extract(archive, tmp)
        return scan_tree(os.path.realpath(tmp), disable)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def tables(per_app):
    """{app: scan result} -> {file name: text}."""
    by_name = collections.defaultdict(dict)
    for app, r in per_app.items():
        for n, kinds in r["names"].items():
            by_name[n][app] = kinds
    rows = sorted(by_name.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    names = ["name\tapps\tsources\tapp_sources"]
    for n, apps in rows:
        kinds = sorted(set().union(*apps.values()), key=KINDS.index)
        cite = ";".join(f"{a}:{'+'.join(sorted(k, key=KINDS.index))}" for a, k in sorted(apps.items()))
        names.append(f"{n}\t{len(apps)}\t{','.join(kinds)}\t{cite}")
    apps = ["app\tnames\t" + "\t".join(KINDS) + "\tdynamic_sites\tcustom_symbols\tunreadable"]
    for app, r in sorted(per_app.items()):
        per_kind = [sum(1 for k in r["names"].values() if kind in k) for kind in KINDS]
        dyn = ",".join(f"{k}:{r['dynamic'][k]}" for k in ("objc-call", "swiftui-call") if r["dynamic"][k]) or "-"
        custom = len({n for n, _ in r["custom"]})
        apps.append(f"{app}\t{len(r['names'])}\t" + "\t".join(map(str, per_kind))
                    + f"\t{dyn}\t{custom}\t{len(r['unreadable'])}")
    custom = ["name\tapp\tcatalog"]
    for app, r in sorted(per_app.items()):
        for n, rel in sorted(r["custom"]):
            custom.append(f"{n}\t{app}\t{rel}")
    return {"names.tsv": "\n".join(names) + "\n", "apps.tsv": "\n".join(apps) + "\n",
            "custom.tsv": "\n".join(custom) + "\n"}


def run_corpus(cache, out, disable, only):
    acquire.check_cache(cache)
    corpus = json.load(open(acquire.CORPUS))
    per_app, bad = {}, 0
    for e in corpus["apps"]:
        if only and e["id"] not in only:
            continue
        try:
            path = acquire.fetch(e, cache)
            per_app[e["id"]] = r = scan_archive(e, path, disable)
        except macho.Reject as x:
            print(f"REJECT {e['id']} {x}")
            bad += 1
            continue
        for u in r["unreadable"]:
            print(f"UNREADABLE {e['id']} {u}")
        print(f"ok {e['id']}: {len(r['names'])} names, dynamic {dict(r['dynamic'])}, custom {len(r['custom'])}")
    os.makedirs(out, exist_ok=True)
    for name, text in tables(per_app).items():
        with open(os.path.join(out, name), "w") as f:
            f.write(text)
    return bad


def run_fixture(disable):
    tmp = tempfile.mkdtemp(prefix="u10-4-2-fixture-")
    try:
        fixture.plant(tmp)
        r = scan_tree(tmp, disable)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    bad = 0
    for name, kind in sorted(fixture.EXPECTED.items()):
        if kind in r["names"].get(name, ()):
            print(f"ok {name} ({kind})")
        else:
            print(f"MISSING {name} ({kind})")
            bad += 1
    return 1 if bad else 0


def main(argv):
    args = argv[1:]
    opts = {"--cache": acquire.default_cache(), "--out": ROOT}
    for k in list(opts):
        if k in args:
            i = args.index(k)
            opts[k] = args[i + 1]
            del args[i:i + 2]
    disable = []
    while "--disable" in args:
        i = args.index("--disable")
        disable.append(args[i + 1])
        del args[i:i + 2]
    for d in disable:
        if d not in EXTRACTORS:
            print(f"unknown extractor {d}; choose from {', '.join(EXTRACTORS)}", file=sys.stderr)
            return 2
    if args[:1] == ["fixture"]:
        return run_fixture(disable)
    if args[:1] == ["--check"]:
        tmp = tempfile.mkdtemp(prefix="u10-4-2-check-")
        try:
            bad = run_corpus(opts["--cache"], tmp, disable, args[1:])
            for name in TABLES:
                with open(os.path.join(tmp, name)) as a, open(os.path.join(ROOT, name)) as b:
                    if a.read() != b.read():
                        print(f"DRIFT {name}")
                        bad += 1
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
        print("check: " + ("FAIL" if bad else "ok"))
        return 1 if bad else 0
    return 1 if run_corpus(opts["--cache"], opts["--out"], disable, args) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
