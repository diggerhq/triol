#!/usr/bin/env python3
"""Observe the untouched A03 target with A12's planner and record evidence/real-jq.json.

Usage: real.py BINARY [--write]   BINARY comes from research/targets/acquire.sh (outside Git).
Without --write it compares with the committed evidence and exits 1 on any difference.
"""
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import common as c  # noqa: E402

LIB = "/usr/lib/libSystem.B.dylib"
MAIN = "/usr/bin/jq"
SLIDES = ["--slide", MAIN + "=0x8000", "--slide", LIB + "=0x200000000"]


def observe(binary):
    want = c.load(c.MANIFEST)["artifact"]["sha256"]
    got = c.sha256_file(binary)
    if got != want:
        sys.exit("target digest %s != manifest %s" % (got, want))
    imports = [i["name"] for i in c.load(c.INVENTORY)["imports"]]
    t = c.tplan_bin()
    ev = {"v": 0, "target": c.TARGET, "sha256": got, "planner": "runtime/plan tplan (A12)", "runs": {}}
    runs = ev["runs"]

    def rec(name, args, note):
        code, doc = c.tplan(t, args)
        if doc and doc.get("status") == "ok":
            fx = doc["fixups"]
            img0 = [f for f in fx if f["image"] == 0]
            tlv = doc["images"][0].get("tlv")
            doc = {"status": "ok", "entry": doc["entry"], "init_order": doc["init_order"],
                   "main_rebases": sum(1 for f in img0 if f["kind"] == "rebase"),
                   "main_binds": sum(1 for f in img0 if f["kind"] == "bind"),
                   "unresolved_binds": sum(1 for f in img0 if f["kind"] == "bind" and not f["resolved"]),
                   "ignored_commands": doc["images"][0].get("ignored_commands", [])}
            if tlv:
                doc["tlv"] = tlv
        runs[name] = {"exit": code, "result": doc, "note": note}

    with tempfile.TemporaryDirectory() as d:
        notlv = os.path.join(d, "jq.notlv")
        with open(binary, "rb") as fh:
            data = fh.read()
        with open(notlv, "wb") as fh:
            fh.write(c.strip_tlv(data))
        full = os.path.join(d, "full.dylib")
        with open(full, "wb") as fh:
            fh.write(c.flat_provider(LIB, imports))
        short = os.path.join(d, "short.dylib")
        with open(short, "wb") as fh:
            fh.write(c.flat_provider(LIB, [n for n in imports if n != "_malloc"]))
        rec("survey_untouched", ["--survey", binary], "every unsupported mechanism in the untouched target")
        rec("plan_untouched", ["--main", MAIN, "--image", MAIN + "=" + binary] + SLIDES,
            "first divergence of the untouched target; no provider in the store")
        rec("plan_untouched_with_provider",
            ["--main", MAIN, "--image", MAIN + "=" + binary, "--image", LIB + "=" + full] + SLIDES,
            "untouched target with a synthetic flat provider, including __tlv_bootstrap")
        rec("diag_notlv_no_provider", ["--main", MAIN, "--image", MAIN + "=" + notlv] + SLIDES,
            "DIAGNOSTIC copy with TLV markers cleared (temp only): next divergence is the missing provider")
        rec("diag_notlv_full_provider",
            ["--main", MAIN, "--image", MAIN + "=" + notlv, "--image", LIB + "=" + full] + SLIDES,
            "DIAGNOSTIC: with TLV cleared and all 135 names exported, A12 plans every fixup; not a success of the target")
        rec("diag_notlv_missing_malloc",
            ["--main", MAIN, "--image", MAIN + "=" + notlv, "--image", LIB + "=" + short] + SLIDES,
            "DIAGNOSTIC negative: one missing export fails the whole load")
    return ev


def main():
    ev = observe(sys.argv[1])
    text = c.dump(ev)
    if "--write" in sys.argv:
        with open(c.path(c.REAL), "w") as fh:
            fh.write(text)
        print(text, end="")
        return 0
    with open(c.path(c.REAL)) as fh:
        old = fh.read()
    if old != text:
        print(text, end="")
        print("real.py: observation differs from", c.REAL, file=sys.stderr)
        return 1
    print("real.py: observation matches", c.REAL)
    return 0


if __name__ == "__main__":
    sys.exit(main())
