"""Online regression with #424's archive. Test-only allowlist, no installed sources."""
import argparse
import json
import tempfile
import unittest
from pathlib import Path

import imports

HERE = Path(__file__).parent


class Release(unittest.TestCase):
    def test_archive(self):
        spec = HERE / "specs/zsh.json"
        expected = json.loads((HERE / "vectors/zsh.json").read_text())
        rules = imports.load_rules()
        policy = imports.a11.load_policy()
        # Exercise the writer and A11 sidecar validator before policy review.
        # Never change the on-disk policy or claim this as a production pass.
        policy["third_party_licenses"]["allowed"].extend([
            "LicenseRef-Zsh", "LicenseRef-Zsh-Manual", "LicenseRef-Zsh-FAQ",
            "LicenseRef-Public-Domain", "Spencer-86", "FSFUL", "X11",
        ])
        with tempfile.TemporaryDirectory() as root:
            args = argparse.Namespace(spec=spec, dest=None, source=None, root=root)
            result = imports.cmd_import(args, rules, policy)
            self.assertTrue(result["ok"], result["errors"][:3])
            dest = Path(root) / result["dest"]
            table = dest / "SPDX.json"
            report = json.loads(table.read_text())
            rows = {e["path"]: e for e in report["files"]}
            self.assertEqual(len(rows), 1547)
            self.assertEqual(result["tree_sha256"],
                             "018c05b84d3e30bccd33152b3866a2d7b008e2ff2908fa76abdd6df56ea4a9e6")
            self.assertEqual({p: rows[p]["license"] for p in expected}, expected)
            print("TEST POLICY ONLY", result["tree_sha256"], result["licenses"])

            gpl = "Completion/Linux/Command/_qdbus"
            rows[gpl]["license"] = "LicenseRef-Zsh"
            table.write_text(json.dumps(report))
            checked = imports.check_dest(root, result["dest"], rules, policy)
            self.assertIn(("LICENSE_MISMATCH", gpl),
                          [(e["code"], e["file"]) for e in checked["errors"]])

            main = dest / "Src/main.c"
            body = main.read_bytes().split(b"*/", 1)[1]
            for notice in (b"/* Proprietary. No copying. */",
                           b"/* Copyright Example. Redistribution prohibited. */",
                           b"/* Copyright (c) 2027 Example. All rights reserved. */"):
                with self.subTest(notice=notice):
                    main.write_bytes(notice + body)
                    scan = imports.scan_tree(dest, ["LICENCE", "Src/main.c"], rules, policy)
                    self.assertIn(("LICENSE_UNKNOWN", "Src/main.c"),
                                  [(e["code"], e["file"]) for e in scan["errors"]])


if __name__ == "__main__":
    unittest.main()
