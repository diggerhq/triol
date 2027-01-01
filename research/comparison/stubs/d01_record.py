"""STUB for D01 (qa/external/runner.py, PR #22). Replaced by `qa.external.runner` when D01 merges.

Only the two pieces D02 needs: the case-file check and the record shape. `tests/test_altrun.py`
proves this stub equal to the real module whenever `qa.external.runner` is importable.
"""
import re

V = 0


class EvalError(Exception):
    pass


def load_cases_doc(doc):
    if doc.get("v") != V:
        raise EvalError("case file version is not 0")
    for key in ("corpus", "artifact", "allowed_differences", "cases"):
        if key not in doc:
            raise EvalError(f"case file lacks {key}")
    if not re.fullmatch(r"[0-9a-f]{64}", doc["artifact"].get("sha256", "")):
        raise EvalError("artifact sha256 malformed")
    if doc["allowed_differences"]:
        raise EvalError(f"undeclared difference classes {sorted(doc['allowed_differences'])}")
    ids = [c["id"] for c in doc["cases"]]
    if len(ids) != len(set(ids)):
        raise EvalError("duplicate case id")
    n = {k: sum(c.get("expect") == k for c in doc["cases"]) for k in ("valid", "invalid")}
    if n["valid"] < 5 or n["invalid"] < 5:
        raise EvalError(f"need at least five valid and five invalid cases, have {n}")
    return doc


def make_record(A09, doc, case, exe_sha, outcome, raw, pids, info, ccv):
    probe = {"sha256": exe_sha, "source_sha256": doc["artifact"]["sha256"], "build_argv": []}
    rec = A09.make_record(dict(case, probe=doc["artifact"]["name"]), probe, outcome, raw, pids, info, ccv)
    rec["artifact"] = {"name": doc["artifact"]["name"], "sha256": exe_sha,
                       "provenance": doc["artifact"]["provenance"], "corpus": doc["corpus"]}
    rec["expect"] = case["expect"]
    rec["class"] = case["class"]
    return rec
