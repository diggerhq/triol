"""Offline controls for the combined AppKit diagnostic."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.appkit import COLLECTION, KEYS, LAYOUT, UI, check_client
from link.onyx import CG, verify
from link.tirol_display import select, check_bindings, guard_registration
from link.layout import ALLOCATORS, check_delta
from link.imageio import native_heif


class AppKit(unittest.TestCase):
    def test_missing_application_bundle(self):
        test = '    if ([[path pathExtension] caseInsensitiveCompare: @"app"] != NSOrderedSame)'
        body = test + "\n        return;\n    registerURL(path);"
        self.assertEqual(guard_registration(body), "    if (!path) return;\n" + body)
        for changed in ("", body + body, body.replace("NSOrderedSame", "0")):
            with self.assertRaises(ValueError):
                guard_registration(changed)

    def test_optional_elf_backend(self):
        load = "    pthread_once(&backend_once, loadBackend);"
        fixture = "\n".join(["#include <elfcalls.h>", "extern struct elf_calls *_elfcalls;",
                             "static struct {} host;", "static pthread_once_t backend_once;",
                             "loadBackend", "static bool formatAvailable", load,
                             "return host.supported && host.supported(type);", load,
                             "if (!host.open) return nil;"])
        native = native_heif(fixture)
        self.assertNotIn("elfcalls", native)
        self.assertNotIn("loadBackend", native)
        self.assertIn("if (!host.open) return nil;", native)
        self.assertIn("host.supported &&", native)
        for remove in [load, "if (!host.open)", "host.supported &&"]:
            with self.assertRaises(ValueError):
                native_heif(fixture.replace(remove, "", 1))

    def test_reexport_and_ordinal(self):
        info = {"dylibs": [{"name": UI, "kind": "reexport"}, {"name": LAYOUT, "kind": "load"}]}
        binds = [("key", 1, False), ("other", -2, True)]
        providers = [(UI, {"key"}, 1), (LAYOUT, set(), 0)]

        def check(rows):
            verify(info, rows, {"key", "other"}, providers, weak_flat={"other"}, reexports={UI})

        check(binds)
        with self.assertRaises(ValueError):
            check([("key", 2, False), binds[1]])
        info["dylibs"][0]["kind"] = "load"
        with self.assertRaises(ValueError):
            check(binds)

    def test_strict_layout_bindings(self):
        local = ("local", -3, False)
        before = [local, ("external", -2, False)]
        after = [local, ("external", 2, False)]
        check_delta(before, after, {"local"}, 2)
        for bad in [before, after[:-1], after + after[-1:], [local, ("external", 3, False)],
                    [local, ("external", 2, True)], [local, ("other", 2, False)],
                    [("local", 1, False), after[1]]]:
            with self.assertRaises(ValueError):
                check_delta(before, bad, {"local"}, 2)
        with self.assertRaises(ValueError):
            check_delta(before, after, set(), 2)

    def test_allocator_lookup(self):
        self.assertEqual(ALLOCATORS, {"__Znwm", "__ZdlPvm"})
        names = ("__Znwm", "__ZdlPvm", "external")
        before = [(name, -2, False) for name in names]
        after = [("__Znwm", -3, False), ("__ZdlPvm", -3, False), ("external", 6, False)]
        check_delta(before, after, set(), 6, ALLOCATORS)
        with self.assertRaises(ValueError):
            check_delta(before, after, set(), 6)
        for index, name in enumerate(names):
            wrong = 6 if index < 2 else -3
            for ordinal, weak in [(wrong, False), (after[index][1], True)]:
                bad = after.copy()
                bad[index] = (name, ordinal, weak)
                with self.subTest(binding=bad[index]), self.assertRaises(ValueError):
                    check_delta(before, bad, set(), 6, ALLOCATORS)

    def test_client_names(self):
        direct = {f"direct{i}" for i in range(84)}
        required = direct | KEYS
        weak = {f"weak{i}" for i in range(6)}
        direct.update({"_NSApplicationMain", "_NSBeep"})
        providers = {UI: KEYS, LAYOUT: set(), COLLECTION: set()}
        check_client(required, weak, direct, providers)
        for name in ("_NSApplicationMain", "_NSBeep", "direct0"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                check_client(required, weak, direct - {name}, providers)
        with self.assertRaises(ValueError):
            check_client(required, weak, direct, {**providers, UI: set()})
        with self.assertRaises(ValueError):
            check_client(required, weak, direct, {**providers, LAYOUT: {"weak0"}})


class DisplayTests(unittest.TestCase):
    def test_selection(self):
        alloc = "processDisplay = [[NSDisplay alloc] init];"
        self.assertIn("[[TirolDisplay alloc] init]", select(alloc))
        for wrong in ("", alloc + alloc):
            with self.assertRaises(ValueError):
                select(wrong)

    def test_binding(self):
        old = [("_objc_msgSend", -2, False)]
        meta = "_OBJC_METACLASS_$_CGWindow"
        added = [(meta, 2, False), ("_CGBitmapContextCreateWithData", 2, False)]
        good = old + added
        check_bindings(old, good, [UI, CG])
        for wrong in (old, good[1:], good + old):
            with self.assertRaises(ValueError):
                check_bindings(old, wrong, [UI, CG])
        for entry in added:
            rest = [item for item in good if item != entry]
            for wrong in (rest, rest + [(entry[0], -2, False)], rest + [(entry[0], 1, False)],
                          rest + [(entry[0], 2, True)]):
                with self.assertRaises(ValueError):
                    check_bindings(old, wrong, [UI, CG])


if __name__ == "__main__":
    unittest.main()
