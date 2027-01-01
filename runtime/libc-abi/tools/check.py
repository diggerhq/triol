#!/usr/bin/env python3
"""L05-2 checker: grade an observed libc layout record against vectors/layout.json.

  check.py OBSERVED.json [--oracle vectors/layout.json] [--exports NM.txt]

OBSERVED comes from tools/extract.py (probe compiled against the headers under
test). --exports takes `llvm-nm -gU` (or one-name-per-line) output for the
libc build and requires every exports_required name. Each mismatch is reported
by type and field name. Exit 0 only when nothing FAILs. Original (Apache-2.0)."""
import argparse, json, pathlib, sys

HERE = pathlib.Path(__file__).resolve().parent.parent


def expected_values(oracle, observed):
    exp = {}

    def add_type(name, t):
        exp[f"{name}.size"] = t["size"]
        exp[f"{name}.align"] = t["align"]
        for f in t["fields"]:
            exp[f"{name}.{f['name']}.offset"] = f["offset"]
            exp[f"{name}.{f['name']}.size"] = f["size"]
            if "signed" in f:
                exp[f"{name}.{f['name']}.signed"] = int(f["signed"])
        for k in ("elem_size", "elem_signed"):
            if k in t:
                exp[f"{name}.fds_bits.{k}"] = int(t[k])

    for name, t in oracle["types"].items():
        add_type(name, t)
    # struct stat64 is graded only if the headers declare it; it must equal stat.
    if any(k.startswith("stat64.") for k in observed):
        add_type("stat64", oracle["types"]["stat"])
    for name, v in oracle["consts"].items():
        exp[f"const.{name}"] = v
    return exp


def check(oracle, obs, exports=None):
    """Return (lines, counts). Lines start with PASS/FAIL/PENDING/NOT-RUN."""
    out, counts = [], {"PASS": 0, "FAIL": 0, "PENDING": 0, "NOT-RUN": 0}

    def rec(status, msg):
        counts[status] += 1
        if status != "PASS":
            out.append(f"{status} {msg}")

    values = obs.get("values", {})
    exp = expected_values(oracle, values)
    for key, want in exp.items():
        if key not in values:
            rec("FAIL", f"{key}: missing from probe output (expected {want})")
        elif values[key] != want:
            rec("FAIL", f"{key}: expected {want} observed {values[key]}")
        else:
            rec("PASS", key)
    dyn = oracle.get("dynamic", {})
    for key in values:
        if key not in exp and key not in dyn:
            rec("FAIL", f"{key}: not in oracle (observed {values[key]})")

    # Field order by name: report every field whose offset rank moved.
    for name, t in oracle["types"].items():
        for tname in [name] + (["stat64"] if name == "stat" and "stat64.size" in values else []):
            want = [f["name"] for f in sorted(t["fields"], key=lambda f: f["offset"])]
            have = [f for f in want if f"{tname}.{f}.offset" in values]
            got = sorted(have, key=lambda f: values[f"{tname}.{f}.offset"])
            moved = [f for f, g in zip([w for w in want if w in have], got) if f != g]
            if moved:
                rec("FAIL", f"{tname}: field order differs at {', '.join(moved)} "
                            f"(observed order {', '.join(got)})")

    for key, want in dyn.items():
        if obs.get("source", {}).get("kind") != "run":
            rec("NOT-RUN", f"{key}: dynamic check needs a run on the target (expected {want})")
        elif key not in values:
            rec("FAIL", f"{key}: missing from run output (expected {want})")
        elif values[key] != want:
            rec("FAIL", f"{key}: expected {want} observed {values[key]}")
        else:
            rec("PASS", key)

    syms = obs.get("symbols", {})
    never = oracle["suffix_rules"]["arm64_never"]
    if obs.get("source", {}).get("kind") == "ir":
        for s in oracle["symbols"]:
            got = syms.get(s["name"])
            if got is None:
                rec("FAIL", f"symbol {s['name']}: missing from probe output")
            elif any(x in got for x in never):
                rec("FAIL", f"symbol {s['name']}: {got} carries a suffix arm64 never uses")
            elif s.get("status") == "pending":
                rec("PENDING", f"symbol {s['name']}: observed {got}; arm64 name not yet established")
            elif got != s["link_name"]:
                rec("FAIL", f"symbol {s['name']}: expected {s['link_name']} observed {got}")
            else:
                rec("PASS", s["name"])
        for name in syms:
            if name not in {s["name"] for s in oracle["symbols"]}:
                rec("FAIL", f"symbol {name}: not in oracle (observed {syms[name]})")
    else:
        rec("NOT-RUN", "symbols: link names come from the IR form of the probe")

    if exports is not None:
        for s in oracle["symbols"]:
            for name in s["exports_required"]:
                rec("PASS" if name in exports else "FAIL", f"export {name} ({s['name']}) missing")
        for name in exports:
            if any(x in name for x in never):
                rec("FAIL", f"export {name}: suffix arm64 never uses")
    return out, counts


def read_exports(path):
    names = set()
    for line in pathlib.Path(path).read_text().splitlines():
        parts = line.split()
        if parts:
            names.add(parts[-1])
    return names


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("observed")
    ap.add_argument("--oracle", default=str(HERE / "vectors" / "layout.json"))
    ap.add_argument("--exports")
    a = ap.parse_args()
    oracle = json.loads(pathlib.Path(a.oracle).read_text())
    obs = json.loads(pathlib.Path(a.observed).read_text())
    if oracle.get("v") != 0 or obs.get("v") != 0:
        sys.exit("check: unsupported record version")
    lines, counts = check(oracle, obs, read_exports(a.exports) if a.exports else None)
    for line in lines:
        print(line)
    label = obs.get("source", {}).get("label") or a.observed
    print(f"L05-2 {label}: " + " ".join(f"{k.lower()}={v}" for k, v in counts.items()))
    sys.exit(1 if counts["FAIL"] else 0)


if __name__ == "__main__":
    main()
