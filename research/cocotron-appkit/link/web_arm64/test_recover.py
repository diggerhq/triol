# SPDX-License-Identifier: Apache-2.0
"""Test recovery against the actual WebKit input reader with synthetic pins."""

import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import recover
from transform import draw


class Recovery(unittest.TestCase):
    def test_inventory(self):
        stock, parents = recover.pins()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build = root / "build"
            build.mkdir()
            ui = root / "ui_draw"
            ui.mkdir()
            cf = root / "cf_overlay"
            cf.mkdir()
            paths = {}
            for i, key in enumerate(stock | parents):
                data = bytes.fromhex("cffaedfe0c0000010000000006000000") + key.encode()
                paths[key] = build / str(i)
                paths[key].write_bytes(data)
                group = stock if key in stock else parents
                group[key] = hashlib.sha256(data).hexdigest()
            (ui / "images.json").write_text(
                json.dumps({k: {"sha256": v} for k, v in stock.items()})
            )
            (cf / "closure.json").write_text(json.dumps(list(parents.items())))
            with patch.object(recover, "LINK", root), patch.object(draw, "HERE", ui):
                out = root / "complete"
                self.assertTrue(recover.recover(out, [build]))
                a = SimpleNamespace(runtime=out / "runtime", layout=out / "layout.json")
                _, files = draw.inputs(a)
                self.assertEqual(
                    {k: Path(v).resolve() for k, v in files.items()},
                    {k: paths[k] for k in stock},
                )
                self.assertEqual(
                    json.loads((out / "paths.json").read_text()),
                    {k: str(paths[k]) for k in parents},
                )
                paths[next(iter(parents))].write_bytes(b"bad parent")
                partial = root / "partial"
                self.assertFalse(recover.recover(partial, [build]))
                self.assertTrue((partial / "layout.json").exists())
                self.assertFalse((partial / "paths.json").exists())
                paths[recover.DYLD].write_bytes(b"bad interpreter")
                broken = root / "broken"
                self.assertFalse(recover.recover(broken, [build]))
                self.assertFalse((broken / "layout.json").exists())


if __name__ == "__main__":
    unittest.main()
