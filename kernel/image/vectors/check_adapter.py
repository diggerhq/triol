#!/usr/bin/env python3
"""Run the host adapter (examples/plan.rs) over every vector in v0.json and
compare its JSON with the independent expectation. Also plans any A04
artifacts passed as extra arguments and prints their records.

    python3 check_adapter.py ADAPTER [A04_FILE...]
"""
import json
import pathlib
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent


def run(adapter, files):
    p = subprocess.run([adapter, *files], capture_output=True, text=True)
    return [json.loads(line) for line in p.stdout.splitlines()], p.returncode


def main():
    adapter, extra = sys.argv[1], sys.argv[2:]
    doc = json.loads((HERE / "v0.json").read_text())
    assert doc["v"] == 0
    with tempfile.TemporaryDirectory() as d:
        paths = []
        for vec in doc["vectors"]:
            p = pathlib.Path(d, vec["name"])
            p.write_bytes(bytes.fromhex(vec["input"]))
            paths.append(str(p))
        recs, code = run(adapter, paths)
    bad = [(v["name"], v["expect"], r.get("expect")) for v, r in zip(doc["vectors"], recs)
           if r.get("expect") != v["expect"]]
    if len(recs) != len(doc["vectors"]) or bad:
        for name, want, got in bad:
            print("MISMATCH %s: want %s got %s" % (name, want, got))
        sys.exit("adapter disagrees on %d of %d vectors" % (len(bad), len(doc["vectors"])))
    if code != 1:
        sys.exit("adapter exit %d with failing vectors present, expected 1" % code)
    print("adapter agrees on %d vectors" % len(recs))
    if extra:
        recs, code = run(adapter, extra)
        for r in recs:
            print(json.dumps(r, sort_keys=True))
        print("A04 artifacts: %d planned, exit %d" % (len(recs), code))
        if code != 0:
            sys.exit(1)


if __name__ == "__main__":
    main()
