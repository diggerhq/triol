"""Reject a fabricated count, a hand-edited selection and a dropped object."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def reject(args, message):
    result = subprocess.run([sys.executable, "-I", *args, "--check"],
                            capture_output=True, text=True)
    if result.returncode != 1 or message not in result.stdout or result.stderr:
        raise SystemExit(f"unexpected control result: {result}")
    print("rejected as expected:", message)


with tempfile.TemporaryDirectory() as tmp:
    mutant = Path(tmp) / "mutant"
    coverage = Path("results/coverage.json")
    table = Path("results/build-files.tsv")
    recompute = ["tools/coverage.py", "candidates.json", "results/scan.json"]
    check = ["tools/decide.py", "candidates.json", coverage, "results/decision.json"]
    data = json.loads(coverage.read_text())
    data["coverage"][0]["classes"]["compiled"]["names"] += 1
    mutant.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n")
    reject([*recompute, table, "../v2-demand", mutant], "coverage check: FAIL")

    lines = table.read_text().splitlines(keepends=True)
    i = next(i for i, line in enumerate(lines) if "_OBJC_CLASS_$_" in line)
    lines[i] = lines[i].rsplit("\t", 1)[0] + "\t-\n"
    mutant.write_text("".join(lines))
    reject([*recompute, mutant, "../v2-demand", coverage], "coverage check: FAIL")

    pick = json.loads(Path("results/decision.json").read_text())["choice"]["AppKit"]
    mutant.write_text(Path("DECISION.md").read_text().replace(pick["choice"], pick["runner_up"], 1))
    reject([*check, mutant], "decide check: FAIL")

    # A category must not inflate class coverage. Class and metaclass
    # binds from the same app count once, disjoint consumers still count.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import scan
    if scan.IMPL.findall("@implementation Foo (Extra)\n@end\n@implementation Bar\n@end") != ["Bar"]:
        raise SystemExit("category counted as a class")
    lib = scan.FW_LIB["Foundation"]
    Path(tmp, "matrix.tsv").write_text(
        "apps\tkind\tlib\tsymbol\tapp_ids\n"
        f"2\tobjc_class\t{lib}\t_OBJC_CLASS_$_Foo\ta,b\n"
        f"2\tobjc_class\t{lib}\t_OBJC_METACLASS_$_Foo\tb,c\n")
    if scan.demand(tmp, "Foundation")["objc_class"] != {"Foo": 3}:
        raise SystemExit("class and metaclass app union failed")
    print("class scan and app union: PASS")
