"""Offline controls for the strict text library link."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link import strict


class Bindings(unittest.TestCase):
    def test_dependencies(self):
        image = {"dylibs": [{"name": strict.CF, "kind": "load"}]}
        counts = {strict.CF: 1}
        good = [(strict.STRING, 1, False)]
        strict.check_bindings(image, good, counts)
        for ordinal, weak in ((-2, False), (0, False), (2, False), (1, True)):
            with self.subTest(ordinal=ordinal, weak=weak), self.assertRaises(ValueError):
                strict.check_bindings(image, [(strict.STRING, ordinal, weak)], counts)
        with self.assertRaises(ValueError):
            strict.check_bindings(image, [], counts)
        image["dylibs"][0]["kind"] = "weak"
        with self.assertRaises(ValueError):
            strict.check_bindings(image, good, counts)


class FontCoverage(unittest.TestCase):
    def test_missing_exports(self):
        from link.fonts import verify
        required = {f"client{i}" for i in range(60)}
        appkit = {f"appkit{i}" for i in range(57)}
        constants = {f"{prefix}{i}" for prefix in ("client", "appkit") for i in range(5)}
        exports = required | appkit
        verify(required, appkit, constants, exports)
        for missing in ("client5", "appkit5"):
            with self.subTest(missing=missing), self.assertRaises(ValueError):
                verify(required, appkit, constants, exports - {missing})
        with self.assertRaises(ValueError):
            verify(required, appkit, constants | {"client5"}, exports)


class OnyxBindings(unittest.TestCase):
    def test_exact_provider_and_residual_imports(self):
        from link.onyx import verify
        image = {"dylibs": [{"name": name, "kind": "load"} for name in ("CG", "O2")]}
        demand = ["font", "glyph", "external"]
        providers = [("CG", {"font"}, 1), ("O2", {"glyph"}, 1)]
        good = [("font", 1, False), ("glyph", 2, False), ("external", -2, False)]
        verify(image, good, demand, providers)
        for bad in [("glyph", 1, False), ("glyph", -2, False), ("glyph", 2, True)]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                verify(image, [good[0], bad, good[2]], demand, providers)
        for wrong in (good[:-1], good + [good[0]]):
            with self.assertRaises(ValueError):
                verify(image, wrong, demand, providers)
        with self.assertRaises(ValueError):
            verify(image, good, demand, providers[::-1])
        with self.assertRaises(ValueError):
            verify(image, good, demand, [providers[0], ("O2", set(), 1)])


class FontEngines(unittest.TestCase):
    def test_engine_names(self):
        from link.engines import check_engines
        onyx = {f"_FT_{i}" for i in range(46)}
        shaping = {f"_hb_{i}" for i in range(48)}
        text = shaping | {"_FT_Get_Kerning", "_FT_0"}
        ft = onyx | {"_FT_Get_Kerning"}
        check_engines(ft, shaping, onyx, text)
        for bad_ft, bad_hb in [(onyx, shaping), (ft - {"_FT_1"}, shaping),
                               (ft, shaping - {"_hb_0"}), (ft, shaping | {"_extra"})]:
            with self.assertRaises(ValueError):
                check_engines(bad_ft, bad_hb, onyx, text)

    def test_weak_flat_strength(self):
        from link.onyx import verify
        info = {"dylibs": []}
        name = "___darling_vchroot_expand"
        binds = [(name, -2, True)]
        verify(info, binds, {name}, [], weak_flat={name})
        with self.assertRaises(ValueError):
            verify(info, binds, {name}, [])
        with self.assertRaises(ValueError):
            verify(info, [(name, -2, False)], {name}, [], weak_flat={name})
        with self.assertRaises(ValueError):
            verify(info, [], set(), [], weak_flat={name})


class FontconfigBindings(unittest.TestCase):
    def test_fontconfig_provider(self):
        from link.fontconfig import FT, check_fc
        info = {"dylibs": [{"name": FT, "kind": "load"}]}
        ft = {f"_FT_{i}" for i in range(19)}
        xml = {f"_XML_{i}" for i in range(11)}
        good = [(n, 1, False) for n in ft] + [(n, -2, False) for n in xml]
        check_fc(info, good, ft | xml, ft)
        for ordinal, weak in [(-2, False), (1, True), (2, False)]:
            with self.subTest(ordinal=ordinal, weak=weak), self.assertRaises(ValueError):
                check_fc(info, [(good[0][0], ordinal, weak)] + good[1:], ft | xml, ft)
        with self.assertRaises(ValueError):
            check_fc(info, good, ft | xml, ft - {"_FT_0"})
        with self.assertRaises(ValueError):
            check_fc(info, good[:-1], ft | xml - {good[-1][0]}, ft)
