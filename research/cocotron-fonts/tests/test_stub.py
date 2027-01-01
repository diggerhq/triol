"""Named stub tests (N01-2-3). test_every_stub_traps is the test the ticket
names: a stub that returns anything instead of trapping fails it, which
test_metric_returning_stub_fails proves for every function."""
import os, sys, tempfile, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "tools"))
import stubcheck  # noqa: E402


class StubTraps(unittest.TestCase):
    def test_every_stub_traps(self):
        fails = stubcheck.check(verbose=False)
        self.assertEqual(fails, [])

    def test_declarations_cover_the_ticket(self):
        names = {d[0] for d in stubcheck.declarations()}
        self.assertEqual(len(names), 22)
        self.assertIn("TirolFontBackendRegistryGeneration", names)
        self.assertIn("FcPatternGetInteger", names)

    def test_metric_returning_stub_fails(self):
        with open(stubcheck.STUB) as f:
            src = f.read()
        for name, what, _n, kind in stubcheck.declarations():
            with self.subTest(name=name), tempfile.TemporaryDirectory() as t:
                p = os.path.join(t, "mutant.c")
                with open(p, "w") as f:
                    f.write(stubcheck.mutant(src, name, kind))
                fails = stubcheck.check(p, verbose=False)
                self.assertEqual(fails, ["%s: returned a value instead of trapping (exit 0)" % name])

    def test_extra_stub_symbol_fails(self):
        with open(stubcheck.STUB) as f:
            src = f.read() + "\ndouble TirolFontBackendAscent(void) { return 12.0; }\n"
        with tempfile.TemporaryDirectory() as t:
            p = os.path.join(t, "extra.c")
            with open(p, "w") as f:
                f.write(src)
            fails = stubcheck.check(p, verbose=False)
        self.assertEqual(fails, ["EXTRA stub defines undeclared TirolFontBackendAscent"])

    def test_wrong_report_fails(self):
        with open(stubcheck.STUB) as f:
            src = f.read().replace('UNSUPPORTED("list_fonts")', 'UNSUPPORTED("listfonts")')
        with tempfile.TemporaryDirectory() as t:
            p = os.path.join(t, "wrong.c")
            with open(p, "w") as f:
                f.write(src)
            fails = stubcheck.check(p, verbose=False)
        self.assertEqual(len(fails), 1)
        self.assertTrue(fails[0].startswith("TirolFontBackendListFonts: stderr"), fails)


if __name__ == "__main__":
    unittest.main()
