"""Running the text field input patch twice must patch fresh copies each time."""
import ast
import hashlib
from pathlib import Path
import subprocess
import tempfile
import types
import unittest

LINK = Path(__file__).resolve().parents[1] / "link"


def load_inputs(extra, originals):
    # check.py runs its build on import, so take only the inputs() definition.
    tree = ast.parse((LINK / "ui_routing" / "check.py").read_text())
    node = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "inputs")

    def require(what, got, want):
        if got != want:
            raise ValueError(f"{what}: {got!r} != {want!r}")

    scope = {
        "Path": Path, "subprocess": subprocess, "require": require, "extra": extra,
        "originals": originals, "field": LINK / "ui_field",
        "button": types.SimpleNamespace(digest=lambda p: hashlib.sha256(Path(p).read_bytes()).hexdigest()),
    }
    exec(compile(ast.Module([node], []), "inputs", "exec"), scope)
    return scope["inputs"]


class FieldInputs(unittest.TestCase):
    def test_repeated_runs(self):
        environment = LINK / "ui_environment" / "Environment.swift"
        keyboard = LINK / "ui_keyboard" / "Keyboard.swift"
        before = {p: p.read_bytes() for p in (environment, keyboard)}
        extra = [keyboard]  # shared between builds, as in check.py
        inputs = load_inputs(extra, {})
        with tempfile.TemporaryDirectory() as tmp:
            for run in ("first", "second"):
                work = Path(tmp) / run
                work.mkdir()
                sources = [environment]
                inputs(work, sources)
                self.assertEqual(sources, [work / "input" / "Environment.swift"])
                self.assertEqual(extra, [work / "input" / "Keyboard.swift"])
                self.assertIn("struct EditingScope", extra[0].read_text())
                self.assertIn("var identity: ObjectIdentifier", sources[0].read_text())
        self.assertEqual({p: p.read_bytes() for p in before}, before)


if __name__ == "__main__":
    unittest.main()
