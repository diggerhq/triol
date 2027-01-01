"""Tamper negatives for the committed results (N01-2-3)."""
import json, os, shutil, sys, tempfile, unittest

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, "tools"))
import check  # noqa: E402

RES = os.path.join(HERE, "results")


class Committed(unittest.TestCase):
    def setUp(self):
        self.t = tempfile.mkdtemp()
        for n in ("fonts-files.tsv", "build-files.tsv", "summary.json"):
            shutil.copy(os.path.join(RES, n), self.t)
        self.p = lambda n: os.path.join(self.t, n)

    def tearDown(self):
        shutil.rmtree(self.t)

    def verify(self):
        return check.verify(self.p("fonts-files.tsv"), self.p("build-files.tsv"), self.p("summary.json"))

    def edit(self, name, old, new):
        with open(self.p(name)) as f:
            s = f.read()
        self.assertIn(old, s)
        with open(self.p(name), "w") as f:
            f.write(s.replace(old, new, 1))

    def test_committed_verifies(self):
        self.assertEqual(self.verify(), [])

    def test_edited_total_rejected(self):
        with open(self.p("summary.json")) as f:
            s = json.load(f)
        s["total"]["demanded_classes_defined"] += 1
        with open(self.p("summary.json"), "w") as f:
            json.dump(s, f)
        self.assertIn("REJECT /total/demanded_classes_defined: committed 163, reproduced 162", self.verify())

    def test_edited_delta_rejected(self):
        with open(self.p("summary.json")) as f:
            s = json.load(f)
        s["delta_vs_n01_2"]["total"]["files_ok"] = 6
        with open(self.p("summary.json"), "w") as f:
            json.dump(s, f)
        self.assertIn("REJECT /delta_vs_n01_2/total/files_ok: committed 6, reproduced 5", self.verify())

    def test_failed_tu_rejected(self):
        self.edit("fonts-files.tsv", "AppKit/NSFont.m\ttext\tok\t\tNSFont,NSNibFontNameTranslator",
                  "AppKit/NSFont.m\ttext\tfail\terror: 'ft2build.h' file not found\t-")
        errs = self.verify()
        self.assertIn("REJECT positive: AppKit/NSFont.m fail: error: 'ft2build.h' file not found", errs)
        self.assertIn("REJECT positive: NSFont.m does not define _OBJC_CLASS_$_NSFont", errs)

    def test_freetype_header_read_rejected(self):
        self.edit("fonts-files.tsv", "TirolFontBackendHasFaceForName\t-",
                  "TirolFontBackendHasFaceForName\t/usr/include/freetype2/ft2build.h")
        self.assertIn("REJECT positive: AppKit/NSFontDescriptor.m read FreeType headers /usr/include/freetype2/ft2build.h",
                      self.verify())

    def test_undeclared_backend_symbol_rejected(self):
        self.edit("fonts-files.tsv", "TirolFontBackendIsEmojiStandIn", "TirolFontBackendIsEmojiStandIn,FT_Load_Glyph")
        self.assertIn("REJECT positive: AppKit/NSFont.m leaves undeclared backend symbols ['FT_Load_Glyph']", self.verify())


if __name__ == "__main__":
    unittest.main()
