"""Measure the pinned N01-2-2 sources with additional I01 imports."""
import argparse
import csv
import copy
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PIN = "e73595df1543f4724c342e394703e82ce5b9c3b3"
LAYOUT = "AppKit/AppKitIvarLayout.h"
RANGES = "Foundation/NSRangeEntries.h"


def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args])


def objects(work, name, spec, cache):
    if cache:
        return cache / name
    repo = work / name
    subprocess.run(["git", "init", "-q", repo], check=True)
    git(repo, "fetch", "--depth=1", spec["url"], spec["revision"])
    return repo


def headers(work, ui, darling, cache):
    scans = {}
    for name in ("cocotron", "foundation"):
        path = HERE / (name + ".json")
        spec = json.loads(path.read_text())
        rev = spec["revision"]
        link = ui.SPEC["revision"] + ":src/external/" + name
        if git(darling, "rev-parse", link).decode().strip() != rev:
            sys.exit("unexpected Darling submodule " + name)
        repo = objects(work, name, spec, cache)
        src = work / (name + "-src")
        for item in spec["files"]:
            dest = src / item
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(git(repo, "show", rev + ":" + item))
        (src / "LICENSES").mkdir()
        (src / "LICENSES/COPYING").write_bytes(
            git(darling, "show", ui.SPEC["revision"] + ":LICENSE"))
        target = name + "-import"
        scanner = [sys.executable, ROOT / "policy/imports/imports.py", "--root", work]
        subprocess.run([*scanner, "import", path, "--source", src, "--dest", target], check=True)
        subprocess.run([*scanner, "check", target], check=True)
        scan = json.loads((work / target / "SPDX.json").read_text())
        if {row["path"] for row in scan["files"]} != set(spec["files"]) | {"LICENSES/COPYING"}:
            sys.exit("incomplete scan " + name)
        scans[name] = scan
    return scans


def predecessor(work, cache):
    repo = objects(work, "triol", dict(url="https://github.com/diggerhq/triol",
                                       revision=PIN), cache)
    checkout = work / "predecessor"
    checkout.mkdir()
    archive = git(repo, "archive", PIN, "research/uifoundation", "research/v2-demand",
                  "policy/imports", "policy/provenance")
    subprocess.run(["tar", "-xf", "-"], cwd=checkout, input=archive, check=True)
    path = checkout / "research/uifoundation/check.py"
    spec = importlib.util.spec_from_file_location("ui", path)
    ui = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ui)
    return ui


def table(ui, base, after):
    names = sorted(k for k, row in base["classes"].items()
                   if row.get("blocker") == "Missing " + LAYOUT)
    if len(names) != 7 or base["classes"]["NSTextStorage"]["blocker"] != "Missing " + RANGES:
        sys.exit("unexpected baseline blockers")
    names.append("NSTextStorage")
    apps = {}
    with (ui.ROOT / "research/v2-demand/matrix.tsv").open() as stream:
        for row in csv.DictReader(stream, delimiter="\t"):
            name = row["symbol"].removeprefix("_OBJC_CLASS_$_")
            if name in names and "/AppKit.framework/" in row["lib"]:
                apps[name] = row["app_ids"].split(",")
    result = {}
    for name in names:
        before = base["classes"][name]
        row = after["classes"][name]
        if len(set(apps[name])) != before["apps"] or not before["missing_in_310"]:
            sys.exit("unexpected matrix cells for " + name)
        if row["blocker"] in ("Missing " + LAYOUT, "Missing " + RANGES):
            sys.exit("original header still missing for " + name)
        passed = row["build"] == "pass"
        result[name] = dict(source=row["source"], before=before["blocker"],
                            blocker=row["blocker"], build=row["build"],
                            compiled=len(apps[name]) if passed else 0,
                            compiled_apps=apps[name] if passed else [],
                            missing_apps=[] if passed else apps[name])
    return result


def verify(actual, expected):
    if actual != expected:
        raise ValueError("measurement differs from report")


def run(work, cache, record):
    ui = predecessor(work, cache)
    darling = objects(work, "darling", ui.SPEC, cache)
    scans = headers(work, ui, darling, cache)
    digest = ui.stage(work, darling)
    os.environ.pop("CPATH", None)
    base = ui.measure(work, digest)
    if base != json.loads((ui.HERE / "report.json").read_text()):
        sys.exit("predecessor mismatch")
    cocotron = work / "cocotron-import"
    paths = [cocotron / "AppKit/include", cocotron / "QuartzCore/include",
             work / "foundation-import/include"]
    os.environ["CPATH"] = os.pathsep.join(map(str, paths))
    after = ui.measure(work, digest)
    rows = table(ui, base, after)
    report = dict(v=0, predecessor=PIN, ui_sha256=digest, classes=rows,
                  scans=scans, host_probed_cells=after["host_probed_cells"])

    # Change only the temporary import, after checking its complete manifest.
    layout = paths[0] / LAYOUT
    layout.rename(work / layout.name)
    negative = ui.measure(work, digest)
    for name in rows:
        if negative["classes"][name].get("blocker") != "Missing " + LAYOUT:
            sys.exit("layout removal missed " + name)
    print("PASS: removing", LAYOUT, "restored first failure for", len(rows), "classes")

    edited = copy.deepcopy(report)
    edited["classes"]["NSGlyphInfo"]["compiled"] += 1
    try:
        verify(report, edited)
    except ValueError:
        print("PASS: edited compiled count rejected")
    else:
        sys.exit("accepted edited compiled count")

    path = HERE / "report.json"
    if record:
        path.write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
    verify(report, json.loads(path.read_text()))
    for name, row in rows.items():
        print(name, row["compiled"], "compiled,", len(row["missing_apps"]),
              "missing:", row["blocker"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        run(Path(directory), args.cache, args.record)
