"""Exercise the dispatch CLI in a tiny temporary project without touching live state."""
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import shutil
import sys
import tempfile
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]


def rehearsal(tmp):
    for filename in ("dispatch.py", "AGENTS.md", "planning/tasks.json", "docs/contracts.md"):
        target = tmp / filename
        target.parent.mkdir(exist_ok=True)
        shutil.copyfile(ROOT / filename, target)
    spec = importlib.util.spec_from_file_location("test_dispatch", tmp / "dispatch.py")
    controller = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(controller)
    assert controller.ROOT == tmp.resolve()

    def run(*args, fail=False):
        output = io.StringIO()
        with patch.object(sys, "argv", ["dispatch.py", *args]), contextlib.redirect_stdout(output):
            try:
                controller.main()
            except ValueError:
                if not fail:
                    raise
            else:
                assert not fail, (args, output.getvalue())
        return output.getvalue()

    def batch(name, *args, fail=False):
        destination = tmp / name
        run("batch", "--out", str(destination), *args, fail=fail)
        return sorted(destination.glob("*.md"))

    print(run("check").strip())
    assert len(run("ready").splitlines()) == 12
    assert len(batch("out", "--slots", "12")) == 12
    batch("out2", "--only", "A01", fail=True)
    batch("out3", "--only", "B01", fail=True)
    for task in ("A01", "A06"):
        run("accept", task, "--commit", "abcd1234", "--evidence", "SIMULATED")
        assert ("B01" in run("ready")) == (task == "A06")
    batch("out4", "--only", "B01")
    run("reopen", "A01", fail=True)
    run("release", "B01")
    run("reopen", "A01")
    ready = run("ready")
    assert "A01" in ready and "B01" not in ready
    print("Reservations, dependencies, release and reopen OK")

    (tmp / ".coord/state.json").unlink()
    registry = tmp / "planning/tasks.json"
    original = registry.read_text()
    for key, value in [("needs", ["G1"]), ("owns", "kernel/memory"), ("needs", ["GARBAGE"])]:
        jobs = json.loads(original)
        jobs[0][key] = value
        registry.write_text(json.dumps(jobs))
        run("check", fail=True)
    registry.write_text(original)
    print("Cycle, path and missing dependency rejection OK")

    jobs = json.loads(original)
    for job in jobs:
        run("enable", job["id"])
    completed = set()
    rounds = 0
    while "No unreserved" not in run("ready"):
        assert rounds < len(jobs)
        for path in batch(f"set{rounds}"):
            assert path.stem in path.read_text() and path.stem not in completed
            run("accept", path.stem, "--commit", "a" * 40, "--evidence", "SIMULATED")
            completed.add(path.stem)
        rounds += 1
    assert completed == {j["id"] for j in jobs}
    print(f"Simulated all {len(jobs)} tasks to completion in {rounds} batches")


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run without Python optimization so self-test assertions are active")
    with tempfile.TemporaryDirectory() as directory:
        rehearsal(Path(directory))
