"""The Linux routing build's scratch directories must not take a client's output path."""
import ast
from pathlib import Path
import subprocess
import tempfile
import unittest

LINK = Path(__file__).resolve().parents[1] / "link"
CHECK = LINK / "ui_routing" / "check.py"


def load(scope, *names):
    # check.py runs its build on import, so take only the named definitions.
    tree = ast.parse(CHECK.read_text())
    nodes = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in names]
    exec(compile(ast.Module(nodes, []), str(CHECK), "exec"), scope)
    return scope


def require(what, got, want):
    if got != want:
        raise ValueError(f"{what}: {got!r} != {want!r}")


class RoutingOutputs(unittest.TestCase):
    def build(self, work):
        # Every group on, as --ghostty selects, with the routing layers off.
        groups = {g: LINK / d for g, d in [
            ("task", "ui_task"), ("hover", "ui_hover"), ("values", "ui_value_animation"),
            ("safe", "ui_safe_area"), ("lifecycle", "ui_lifecycle"), ("popover", "ui_popover")]}
        layers = dict.fromkeys(["keyboard", "editor", "scroll", "access", "layer", "items", "field",
                                "controls", "effects", "timeline", "attributed", "selection",
                                "transition"])
        scope = load({"Path": Path, "subprocess": subprocess, "require": require, "extra": [],
                      "originals": {}, "HERE": LINK / "ui_routing", **layers, **groups},
                     "private", "lifecycle_sources", "clients")
        sources = [LINK / "ui_structure" / "Structure.swift", LINK / "ui_items" / "Items.swift"]
        scratch = scope["lifecycle_sources"](work, sources, False)
        return scratch, sources, [name for name, _ in scope["clients"](None, None, None)]

    def test_scratch_is_not_a_client(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            scratch, sources, names = self.build(work)
            self.assertIn("lifecycle", names)
            self.assertTrue(scratch.is_dir())
            self.assertEqual([n for n in names if (work / n).exists()], [])
            # The patched private copies are what the library compiles.
            self.assertEqual([p.parent for p in sources], [scratch, scratch])
            self.assertNotEqual(sources[0].read_bytes(), (LINK / "ui_structure/Structure.swift").read_bytes())


if __name__ == "__main__":
    unittest.main()
