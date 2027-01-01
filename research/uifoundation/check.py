"""Reproduce N01-2-2 from a pinned Git tree and compare its evidence."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SPEC = json.loads((HERE / "spec.json").read_text())


def output(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def stage(work, repo):
    rev = SPEC["revision"]
    tree = SPEC["subtree"]
    if not repo:
        repo = work / "git"
        subprocess.run(["git", "init", "-q", repo], check=True)
        output("git", "remote", "add", "origin", SPEC["url"], cwd=repo)
        output("git", "fetch", "--depth=1", "--filter=blob:none", "origin", rev, cwd=repo)
        # Fetch the selected blobs together on partial clones.
        blobs = output("git", "ls-tree", "-r", "--format=%(objectname)",
                       rev, "--", tree, "LICENSE", cwd=repo)
        subprocess.run(["git", "fetch", "-q", "--no-tags", "--stdin", "origin"],
                       input=blobs + "\n", text=True, cwd=repo, check=True, stdout=subprocess.DEVNULL)
    if output("git", "rev-parse", f"{rev}:{tree}", cwd=repo) != SPEC["tree"]:
        sys.exit("wrong UIFoundation tree")
    # Read Git objects, never a potentially modified working copy.
    src = work / "source"
    src.mkdir()
    paths = output("git", "ls-tree", "-r", "--name-only", rev + ":" + tree, cwd=repo)
    names = {path: tree + "/" + path for path in paths.splitlines()}
    names["LICENSES/COPYING"] = "LICENSE"
    for path, upstream in names.items():
        dest = src / path
        dest.parent.mkdir(exist_ok=True, parents=True)
        dest.write_bytes(subprocess.check_output(["git", "show", rev + ":" + upstream], cwd=repo))
    i01 = [sys.executable, ROOT / "policy/imports/imports.py", "--root", work]
    subprocess.run([*i01, "import", HERE / "spec.json", "--source", src, "--dest", "ui"], check=True)
    subprocess.run([*i01, "check", "ui"], check=True)
    scan = (work / "ui/SPDX.json").read_bytes()
    if scan != (HERE / "SPDX.json").read_bytes():
        sys.exit("per-file scan mismatch")
    return json.loads(scan)["tree_sha256"]


def demand():
    # N01-2 #310 text rule after controls (TextField and TextFieldCell).
    text = re.compile(r"NS(Text(?!Field).*|.*Typesetter|Glyph.*|Font.*|.*ParagraphStyle|LayoutManager|SpellChecker|KeyBindingManager|Ruler.*)")
    rows = {}
    for path in sorted((ROOT / "research/v2-demand/ranked").glob("*.tsv")):
        with path.open() as stream:
            for row in csv.DictReader(stream, delimiter="\t"):
                sym = row.get("symbol", "")
                if not sym.startswith("_OBJC_CLASS_$_"):
                    continue
                name = sym.split("$")[1][1:]
                if ("/AppKit.framework/" in row["lib"] and text.fullmatch(name)) or (
                        name == "NSAttributedString" and "/Foundation.framework/" in row["lib"]):
                    rows[name] = dict(owner=path.stem, rank=int(row["rank"]), apps=int(row["apps"]))
    return rows


def measure(work, digest):
    flags = ["clang", *shlex.split(output("gnustep-config", "--objc-flags")),
             "-I" + output("gcc", "-print-file-name=include"), "-Iui/include", "-ferror-limit=1"]
    sources = {}
    for path in sorted((work / "ui/src").glob("*.m")):
        for name in re.findall(r"^@implementation\s+(\w+)[ \t]*$", path.read_text(), re.M):
            sources[name] = path.name
    rows = demand()
    baseline = json.loads((HERE / "baseline.json").read_text())
    matrix = ROOT / "research/v2-demand/matrix.tsv"
    if hashlib.sha256(matrix.read_bytes()).hexdigest() != baseline["matrix_sha256"]:
        sys.exit("E04 matrix changed since #310")
    if sum(rows[n]["apps"] for n in baseline["missing"]) != 141:
        sys.exit("E04 rank counts disagree with #310")
    if len(rows) != 28 or sum(r["apps"] for r in rows.values()) - rows["NSAttributedString"]["apps"] != 181:
        sys.exit("unexpected E04 text demand")
    glue = {"NSFontAttributeName": "NSTextAttributeKeys.m",
            "NSStringDrawingContext": "NSStringDrawingContext.m"}
    for name in glue:
        rows[name] = {"role": "supporting translation unit"}
    for name, row in sorted(rows.items()):
        row.update(build="blocked", link="untested", probe="untested")
        if name not in glue and name != "NSAttributedString":
            row["missing_in_310"] = name in baseline["missing"]
        if name not in sources and name not in glue:
            row["blocker"] = "No class implementation in imported sources"
            if name == "NSAttributedString":
                row["blocker"] = "No NSAttributedString drawing category in imported sources"
            elif name == "NSFont":
                row["blocker"] = "No NSFont implementation; NSCTFont forwards to Darling stubs"
            continue
        row["source"] = source = "ui/src/" + (glue[name] if name in glue else sources[name])
        opts = flags.copy()
        if name == "NSTextTab":
            opts += ["-I" + str(HERE / "host"), "-DNSTextTab=TirolDarlingTab"]
        result = subprocess.run([*opts, "-c", source, "-o", name + ".o"], cwd=work,
                                capture_output=True, text=True)
        if result.returncode:
            error = re.search(r"fatal error: '([^']+)' file not found", result.stderr)
            if not error:
                sys.exit(result.stderr)
            row.update(build="fail", blocker="Missing " + error[1])
            continue
        if name != "NSTextTab":
            sys.exit(f"{name} now compiles; extend link coverage")
        libs = shlex.split(output("gnustep-config", "--base-libs"))
        output(*opts, HERE / "probe.m", "NSTextTab.o", "-l:libgnustep-gui.so.0.32",
               *libs, "-o", "probe", cwd=work)
        output("./probe", cwd=work)
        row.update(build="pass", link="pass", probe="pass", blocker=None)
    if rows["NSTextTab"]["probe"] != "pass":
        sys.exit("Darling tab probe did not pass")
    support = {name: rows.pop(name) for name in glue}
    cells = sum(row["apps"] for row in rows.values()
                if row.get("missing_in_310") and row["probe"] == "pass")
    return dict(tree_sha256=digest, scope="Linux GNUstep host only", classes=rows,
                supporting_units=support, missing_cells_in_310=141, host_probed_cells=cells)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", type=Path, help="existing Darling git repository")
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        report = measure(work, stage(work, args.repo))
        path = HERE / "report.json"
        if args.record:
            path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
        if report != json.loads(path.read_text()):
            sys.exit("measurement differs from report")
        scan_path = work / "ui/SPDX.json"
        scan = json.loads(scan_path.read_text())
        scan["files"] = [f for f in scan["files"] if f["path"] != "src/NSTextTab.m"]
        scan_path.write_text(json.dumps(scan))
        negative = subprocess.run([sys.executable, ROOT / "policy/imports/imports.py",
                                   "--root", work, "check", "ui"], capture_output=True, text=True)
        log = negative.stderr + negative.stdout
        if not negative.returncode or "UNRECORDED_FILE" not in log or "NSTextTab.m" not in log:
            sys.exit("missing scan control did not fail as expected")
        print("PASS: report matches, tab probe passed, missing NSTextTab.m scan record rejected")
