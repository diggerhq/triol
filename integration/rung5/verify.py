"""Validate the draft failure table against captured or freshly replayed C05 output."""
import csv
import hashlib
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
DRAFT = HERE / "draft"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def verify(rows, observations):
    require([r["case"] for r in rows] == list(observations), "missing, extra or reordered row")
    for row in rows:
        case = row["case"]
        actual = observations[case]
        expected = dict(v=0, status=row["status"], reason=row["reason"], detail=row["detail"])
        require(expected == actual, f"{case}: table claims {expected}, observed {actual}")


def check(folder):
    with (HERE / "failures.tsv").open() as f:
        rows = list(csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE))
    observed = json.loads((folder / "observations.json").read_text())
    verify(rows, observed)
    owners = {"probe": "A12/I02-2-1", "probe-omit": "A12/expected"}
    require(set(observed) == {"echo", "ls", "cat", "omit", *owners}, "incomplete cases")
    for row in rows:
        require(row["owner"] == owners.get(row["case"], "A12/I02-2-2"), "wrong owner")
    headers = json.loads((folder / "headers.json").read_text())
    for name in ("echo", "ls", "cat"):
        require(headers["/bin/" + name]["encryption"]["cryptid"] == 0
                and observed[name]["reason"] == "encryption_info", name)
    require(observed["echo"] == observed["omit"], "lookup no longer masked")
    require(observed["probe-omit"]["reason"] == "missing_dylib", "missing removal control")
    require(headers["/usr/lib/libSystem.B.dylib"]["dependency_33"]["at"] == 3584,
            "different dependency boundary")
    for i, row in enumerate(rows):
        altered = rows.copy()
        altered[i] = dict(row, detail="unobserved export _made_up")
        try:
            verify(altered, observed)
        except ValueError:
            continue
        raise ValueError(f"accepted invented cause for {row['case']}")
    images = json.loads((folder / "images.json").read_text())
    require(images["cases"] == hashlib.sha256((HERE / "cases.json").read_bytes()).hexdigest(),
            "case manifest changed")
    control = (folder / "control.txt").read_text().splitlines()
    require(control[:2] == ["C05 K BOOT", "C05 K ENTER pages=29 fp=on"]
            and control[-1].startswith("C05 K EXIT status=0 via=libSystem ")
            and control[-1].endswith("el0_traps=1 el1_traps=0 done"), "invalid QEMU control")
    for filename in ("images.json", "headers.json", "control.txt"):
        require((folder / filename).read_bytes() == (DRAFT / filename).read_bytes(),
                f"changed {filename}, investigate before comparing runs")
    if folder != DRAFT:
        for name in ("echo", "ls", "cat"):
            alone = folder / (name + "-alone") / "launcher.json"
            require(json.loads(alone.read_text()) == observed[name], f"{name}: reduction failed")
        for name, record in observed.items():
            require(json.loads((folder / name / "launcher.json").read_text()) == record,
                    f"{name}: launcher disagreement")
    print(f"PASS {len(rows)} refusals, rejected each invented cause ({folder.name})")


if __name__ == "__main__":
    check(DRAFT)
    if len(sys.argv) == 2:
        check(Path(sys.argv[1]))
