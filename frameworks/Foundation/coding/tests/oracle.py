#!/usr/bin/env python3
"""Cross-checks tc_tool against independent implementations (Python's
plistlib and json) and runs the machine-readable vectors in vectors.json.

Usage: python3 -I tests/oracle.py TC_TOOL VECTORS_JSON [SEED] [COUNT]
Prints one line per check group and exits 1 on any failure.

What is compared byte-for-byte and why only there:
  * binary plists: plistlib flattens and sizes objects the way CF does, but
    it merges repeated booleans (CF gives each repeat a dead slot) and keys
    1/1.0 apart (tc's "typed" policy does the same), so generated trees with
    a repeated boolean are compared semantically only;
  * XML plists: plistlib spells reals with repr() where CF uses %.17g, so
    trees containing reals, or data nested 8+ levels deep, compare
    semantically only;
  * JSON: formatting differs by design; compared by parsing both ways.
"""
import datetime
import json
import math
import plistlib
import random
import subprocess
import sys

TOOL = sys.argv[1]
VECTORS = sys.argv[2]
SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 5
COUNT = int(sys.argv[4]) if len(sys.argv) > 4 else 300

failures = 0


def run(args, data):
    p = subprocess.run([TOOL] + args, input=data, capture_output=True)
    return p.returncode, p.stdout, p.stderr.decode("utf-8", "replace")


def report(name, ok_count, bad):
    global failures
    if bad:
        failures += 1
        print("FAIL %s: %d ok, %d bad; first: %s" % (name, ok_count, len(bad), bad[0]))
    else:
        print("PASS %s: %d ok" % (name, ok_count))


EPOCH = datetime.datetime(2001, 1, 1)


def rand_string(r):
    pools = ["abcxyz ", "<&>\"'", "\u00e9\u4e2d", "\U0001F600", "0123456789"]
    return "".join(r.choice(r.choice(pools)) for _ in range(r.randrange(0, 20)))


def rand_scalar(r, json_mode):
    k = r.randrange(8 if not json_mode else 5)
    if k == 0:
        return r.choice([True, False])
    if k == 1:
        return r.choice([0, 1, 255, 256, 65535, 65536, -1, -129, 2**31, 2**32, 2**63 - 1, -2**63,
                         r.randrange(-2**40, 2**40)] + ([] if json_mode else [2**64 - 1]))
    if k == 2:
        x = r.choice([0.5, 0.1, 1e300, 1e-300, 123.456, 2.0**60, r.uniform(-1e6, 1e6)])
        return x if x != 0 else 1.5
    if k == 3:
        return rand_string(r)
    if k == 4:
        return None if json_mode else rand_string(r)
    if k == 5:
        return bytes(r.randrange(256) for _ in range(r.randrange(0, 70)))
    if k == 6:
        return EPOCH + datetime.timedelta(seconds=r.randrange(-3 * 10**9, 3 * 10**9))
    return rand_string(r)


def rand_tree(r, depth, json_mode):
    if depth > 4 or r.random() < 0.35:
        return rand_scalar(r, json_mode)
    if r.random() < 0.5:
        return [rand_tree(r, depth + 1, json_mode) for _ in range(r.randrange(0, 18))]
    d = {}
    for _ in range(r.randrange(0, 18)):
        d[rand_string(r)] = rand_tree(r, depth + 1, json_mode)
    return d


def walk(v):
    yield v
    if isinstance(v, list):
        for x in v:
            yield from walk(x)
    elif isinstance(v, dict):
        for k, x in sorted(v.items()):
            yield k
            yield from walk(x)


def depth_of_data(v, d=0):
    if isinstance(v, bytes):
        return d
    if isinstance(v, list):
        return max([depth_of_data(x, d + 1) for x in v] or [0])
    if isinstance(v, dict):
        return max([depth_of_data(x, d + 1) for x in v.values()] or [0])
    return 0


def plist_checks(r):
    bin_same = bin_sem = xml_same = xml_sem = 0
    bad = []
    for i in range(COUNT):
        tree = rand_tree(r, 0, False)
        if not isinstance(tree, (list, dict)):
            tree = [tree]
        py_bin = plistlib.dumps(tree, fmt=plistlib.FMT_BINARY, sort_keys=False)
        py_xml = plistlib.dumps(tree, fmt=plistlib.FMT_XML)
        vals = list(walk(tree))
        bools = [v for v in vals if isinstance(v, bool)]
        comparable_bin = len(bools) == len(set(bools))
        comparable_xml = not any(isinstance(v, float) for v in vals) and depth_of_data(tree) < 8
        # Python-written binary -> tc -> binary (typed uniquing like plistlib)
        rc, out, err = run(["plist", "bin-typed"], py_bin)
        if rc:
            bad.append("case %d: tc refused plistlib binary: %s" % (i, err))
            continue
        if plistlib.loads(out) != tree:
            bad.append("case %d: tc binary does not read back equal in plistlib" % i)
        elif comparable_bin:
            if out != py_bin:
                bad.append("case %d: binary bytes differ from plistlib" % i)
            else:
                bin_same += 1
        else:
            bin_sem += 1
        # Python-written XML -> tc -> XML
        rc, out, err = run(["plist", "xml"], py_xml)
        if rc:
            bad.append("case %d: tc refused plistlib XML: %s" % (i, err))
            continue
        if plistlib.loads(out) != tree:
            bad.append("case %d: tc XML does not read back equal in plistlib" % i)
        elif comparable_xml:
            if out != py_xml:
                bad.append("case %d: XML bytes differ from plistlib" % i)
            else:
                xml_same += 1
        else:
            xml_sem += 1
    report("plist vs plistlib (binary byte-identical %d, semantic-only %d; XML byte-identical %d, semantic-only %d)"
           % (bin_same, bin_sem, xml_same, xml_sem), bin_same + bin_sem + xml_same + xml_sem, bad)


def json_checks(r):
    ok = 0
    bad = []
    for i in range(COUNT):
        tree = rand_tree(r, 0, True)
        if not isinstance(tree, (list, dict)):
            tree = [tree]
        src = json.dumps(tree, ensure_ascii=r.random() < 0.5).encode()
        for out_fmt in ("json", "json-pretty-sorted", "json-noslash"):
            rc, out, err = run(["json", out_fmt], src)
            if rc:
                bad.append("case %d: tc refused Python JSON: %s" % (i, err))
                break
            back = json.loads(out)
            if back != tree or any(type(a) is not type(b) for a, b in zip(walk(back), walk(tree))):
                bad.append("case %d (%s): JSON round trip differs" % (i, out_fmt))
                break
            ok += 1
    # Inputs Python's strict parser rejects must be rejected too.
    for s in ["[1,]", "[01]", "{\"a\":}", "[NaN]", "[\"\\x\"]", "[1 2]", "{\"a\":1,}", "[.5]", "[-]"]:
        try:
            json.loads(s)
            continue
        except ValueError:
            pass
        rc, out, err = run(["json", "json"], s.encode())
        if rc == 0 or "error 3840" not in err:
            bad.append("tc accepted invalid JSON %r" % s)
        else:
            ok += 1
    report("json vs Python json (3 writer options, round trip + type preservation, invalid inputs)", ok, bad)


def uid_refs(v):
    for x in walk(v):
        if isinstance(x, plistlib.UID):
            yield x.data


def keyed_structure():
    bad = []
    rc, out, err = run(["demo", "bin"], b"")
    if rc:
        report("keyed archive structure (plistlib reader)", 0, ["demo failed: " + err])
        return
    a = plistlib.loads(out)
    objs = a.get("$objects", [])
    if list(a.keys()) != ["$version", "$archiver", "$top", "$objects"]:
        bad.append("top-level key order %r" % list(a.keys()))
    if a.get("$version") != 100000 or a.get("$archiver") != "NSKeyedArchiver":
        bad.append("bad $version/$archiver")
    if objs[:1] != ["$null"]:
        bad.append("$objects[0] is not $null")
    if not isinstance(a["$top"].get("root"), plistlib.UID):
        bad.append("$top.root is not a UID")
    for u in uid_refs(a):
        if u >= len(objs):
            bad.append("dangling UID %d" % u)
    for o in objs:
        if isinstance(o, dict) and "$class" in o:
            cd = objs[o["$class"].data]
            if not (isinstance(cd, dict) and isinstance(cd.get("$classname"), str) and
                    cd.get("$classes", [None])[0] == cd["$classname"] and cd["$classes"][-1] == "NSObject"):
                bad.append("bad class dictionary %r" % cd)
            if list(o.keys())[-1] != "$class":
                bad.append("$class is not the last key of %r" % list(o.keys()))
    # Each class dictionary appears once.
    names = [o["$classname"] for o in objs if isinstance(o, dict) and "$classname" in o]
    if len(names) != len(set(names)):
        bad.append("duplicate class dictionaries %r" % names)
    report("keyed archive structure read by plistlib", 1 if not bad else 0, bad)


def python_archive(gadget):
    """An NSKeyedArchiver-layout archive written by plistlib, not by tc."""
    U = plistlib.UID
    objs = [
        "$null",
        {"name": U(2), "age": 7, "score": 2.5, "ratio": 0.5, "flag": True, "blob": b"\x01\x02",
         "friend": U(1), "tags": U(4), "$$weird": U(6 if gadget else 0), "$class": U(3)},
        "Zo\u00eb",
        {"$classname": "Person", "$classes": ["Person", "NSObject"]},
        {"NS.objects": [U(2), U(5)], "$class": U(7)},
        -3,
        {"power": 1, "$class": U(8)},
        {"$classname": "NSArray", "$classes": ["NSArray", "NSObject"]},
        {"$classname": "Gadget", "$classes": ["Gadget", "NSObject"]},
    ]
    top = {"$version": 100000, "$archiver": "NSKeyedArchiver", "$top": {"root": U(1)}, "$objects": objs}
    return plistlib.dumps(top, fmt=plistlib.FMT_BINARY, sort_keys=False)


def keyed_foreign():
    bad = []
    rc, out, err = run(["unarchive"], python_archive(False))
    want = ('Person{age=7,score=2.5,ratio=0.5,flag=1,blob=0102,name="Zo\u00eb",friend=^,'
            'tags=["Zo\u00eb",-3],weird=nil}')
    if rc or out.decode().strip() != want:
        bad.append("plistlib-written archive decoded as %r (%s)" % (out, err))
    rc, out, err = run(["unarchive"], python_archive(True))
    if rc == 0 or "error 4864" not in err or "Gadget" not in err:
        bad.append("secure decode accepted Gadget: rc=%d %s" % (rc, err))
    rc, out, err = run(["unarchive-insecure"], python_archive(True))
    if rc or "Gadget{1}" not in out.decode():
        bad.append("insecure decode of the same archive failed: %s" % err)
    report("keyed: plistlib-written archive decodes; Gadget refused when secure, accepted when not",
           3 - len(bad), bad)


def vectors():
    with open(VECTORS, encoding="utf-8") as f:
        vs = json.load(f)["vectors"]
    ok = 0
    bad = []
    for v in vs:
        data = bytes.fromhex(v["input_hex"]) if "input_hex" in v else v["input"].encode()
        rc, out, err = run(v["args"], data)
        if "expect_error" in v:
            good = rc != 0 and ("error %d" % v["expect_error"]) in err
        elif "expect_hex" in v:
            good = rc == 0 and out.hex() == v["expect_hex"].replace(" ", "")
        else:
            good = rc == 0 and out.decode() == v["expect"]
        if good:
            ok += 1
        else:
            bad.append("%s: rc=%d out=%r err=%s" % (v["id"], rc, out[:200], err.strip()))
    report("vectors.json (%d vectors)" % len(vs), ok, bad)


def main():
    r = random.Random(SEED)
    vectors()
    plist_checks(r)
    json_checks(r)
    keyed_structure()
    keyed_foreign()
    sys.exit(1 if failures else 0)


main()
