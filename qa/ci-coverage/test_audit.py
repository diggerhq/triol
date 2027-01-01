# SPDX-License-Identifier: Apache-2.0
import subprocess
import tempfile
import unittest
from pathlib import Path

import yaml

from audit import ROOT, WORKFLOW, audit, covered


def missing(report):
    return {entry["script"] for entry in report["uncovered"]}


class AuditTests(unittest.TestCase):
    def test_workflow_copy(self):
        baseline = audit(ROOT, WORKFLOW)
        document = yaml.safe_load(WORKFLOW.read_text())
        rows = document["jobs"]["check"]["strategy"]["matrix"]["include"]
        with tempfile.TemporaryDirectory() as tmp:
            copy = Path(tmp) / "components.yml"
            removed = next(row for row in rows if row["run"].startswith("python3 spec/arm64/check.py"))
            rows.remove(removed)
            copy.write_text(yaml.safe_dump(document))
            self.assertNotIn("spec/arm64/check.py", missing(baseline))
            self.assertEqual(missing(audit(ROOT, copy)), missing(baseline) | {"spec/arm64/check.py"})
            rows.append(removed)
            rows.extend(item["row"] for item in baseline["uncovered"])
            copy.write_text(yaml.safe_dump(document))
            self.assertEqual(missing(audit(ROOT, copy)), set())

    def test_wrapper_modes(self):
        guest = "kernel/kevent-ext/qemu/check-qemu.sh"
        wrapper = "kernel/kevent-ext/check.sh"
        checks = {guest, wrapper}
        self.assertEqual(covered(ROOT, [{"run": wrapper}], checks), {wrapper})
        self.assertEqual(covered(ROOT, [{"run": wrapper + " --qemu"}], checks), checks)

    def test_inventory(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "planning").mkdir()
            (root / "planning/tasks.json").write_text(
                '[{"id":"A","owns":"one"},{"id":"B","owns":"one/sub"}]')
            for path in ("one/check.sh", "one/sub/check.py", "one/sub/check-extra.sh",
                         "one/check.log", "one-more/check.sh"):
                script = root / path
                script.parent.mkdir(parents=True, exist_ok=True)
                script.write_text("#!/bin/bash\nclang -c a.c\nmcopy a b\n")
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            (root / "one/check-untracked.py").touch()
            workflow = root / "copy.yml"
            workflow.write_text("""jobs:
  check:
    strategy:
      matrix:
        include:
          - name: one/sub/check-extra.sh
            run: |
              sh ./one/check.sh && python3 -I one/sub/check.py
              echo one/sub/check-extra.sh
              # one/sub/check-extra.sh
              one/sub/check-extra.sh.bak
""")
            report = audit(root, workflow)
            self.assertEqual(report["checks"], 3)
            self.assertEqual(report["uncovered"], [{
                "script": "one/sub/check-extra.sh",
                "row": {"name": "A,B one/sub/check-extra.sh",
                        "run": "bash one/sub/check-extra.sh", "apt": "clang mtools"},
            }])


if __name__ == "__main__":
    unittest.main()
