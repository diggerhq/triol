"""N01-3 offline checks (original). Run from research/objc-link-surface:
python3 -I -m unittest discover -s tests -v

Positive: the committed stub and closure are exactly what the tools produce
from the committed inputs, and every name the strict link left undefined is
an unresolved closure row. Negative: an edited count is rejected, and a stub without _objc_msgSend or
_objc_getClass makes the closure name that symbol unresolved."""
import json, os, shutil, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
RES = os.path.join(ROOT, "results")
MATRIX = os.path.join(ROOT, "..", "v2-demand", "matrix.tsv")
sys.path.insert(0, os.path.join(ROOT, "tools"))
import closure  # noqa: E402
import tbd  # noqa: E402


def py(*args):
    return subprocess.run([sys.executable, "-I"] + list(args), stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True)


class Offline(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def copy(self):
        d = os.path.join(self.tmp, "res")
        shutil.copytree(RES, d)
        return d

    def test_stub_reruns(self):
        p = py(os.path.join(ROOT, "tools", "tbd.py"), os.path.join(RES, "objc-surface.tsv"),
               os.path.join(RES, "symbols.tsv"), os.path.join(RES, "libobjc.tbd"), "--check")
        self.assertEqual(p.returncode, 0, p.stdout)

    def test_closure_reruns(self):
        p = py(os.path.join(ROOT, "tools", "closure.py"), RES, MATRIX, "--check")
        self.assertEqual(p.returncode, 0, p.stdout)
        r = json.load(open(os.path.join(RES, "closure.json")))
        self.assertEqual(sum(r["counts"].values()), r["imported_symbols"])
        self.assertEqual(r["unresolved_objc"], [])

    def test_edited_count_rejected(self):
        d = self.copy()
        path = os.path.join(d, "closure.json")
        r = json.load(open(path))
        r["counts"]["unresolved"] -= 1
        r["counts"]["objc-abi"] += 1
        open(path, "w").write(json.dumps(r, indent=1, sort_keys=True) + "\n")
        p = py(os.path.join(ROOT, "tools", "closure.py"), d, MATRIX, "--check")
        self.assertNotEqual(p.returncode, 0)
        self.assertIn("DRIFT closure.json", p.stdout)

    def test_stub_without_symbol_names_it_unresolved(self):
        text = open(os.path.join(RES, "libobjc.tbd")).read()
        for sym, header in (("_objc_msgSend", "message.h"), ("_objc_getClass", "runtime.h")):
            cut = "".join(l for l in text.splitlines(True) if l.strip() != "- '%s'" % sym)
            self.assertNotEqual(cut, text, sym)
            mut = os.path.join(self.tmp, "mut.tbd")
            open(mut, "w").write(cut)
            self.assertNotIn(sym, tbd.parse(mut))
            tsv, js = closure.compute(RES, MATRIX, mut)
            row = [l.split("\t") for l in tsv.splitlines() if l.startswith(sym + "\t")][0]
            self.assertEqual(row[1:3], ["unresolved", "objc4-public-not-in-stub:" + header])
            self.assertIn(sym, json.loads(js)["unresolved_objc"])

    def test_link_record_consistent(self):
        rows = {r["symbol"]: r for r in tbd.read_tsv(os.path.join(RES, "closure.tsv"))}
        und = tbd.read_tsv(os.path.join(RES, "link-undefined.tsv"))
        link = json.load(open(os.path.join(RES, "link.json")))
        self.assertEqual(len(und), link["strict"]["undefined"])
        self.assertEqual(link["strict"]["undefined_objc"], [])
        self.assertEqual(link["relaxed"]["rc"], 0)
        for u in und:
            self.assertEqual(rows[u["symbol"]]["category"], "unresolved", u["symbol"])
            self.assertEqual(rows[u["symbol"]]["basis"], u["basis"])
        self.assertEqual(link["inputs"]["closure.tsv"], closure.sha(os.path.join(RES, "closure.tsv")))
        self.assertEqual(link["inputs"]["libobjc.tbd"], closure.sha(os.path.join(RES, "libobjc.tbd")))
        for n in link["negatives"]:
            self.assertNotEqual(n["link_rc"], 0)
            self.assertEqual(n["link_undefined"], [n["removed"]])


if __name__ == "__main__":
    unittest.main()
