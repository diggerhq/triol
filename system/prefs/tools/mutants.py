"""Run planted faults in a disposable copy. Require the intended assertion failure."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
cases = [
    ("stale whole-domain writeback", "stress", "overlapping_sync",
     "self.fs.replace(&path, &bytes)", "self.fs.replace(&path, e.disk.as_ref().unwrap_or(&bytes))",
     "lost write in round 1"),
    ("discard dirty keys on failed replace", "smoke", "retry_merges_external_edits_and_tombstones",
     "self.fs.replace(&path, &bytes)", "e.dirty.clear(); self.fs.replace(&path, &bytes)",
     "assertion `left == right` failed"),
    ("drop notices", "smoke", "notices_refresh_cache_and_release_dead_rights",
     "o.owed = Some(gen);", "o.owed = None;", "assertion `left == right` failed"),
]
with tempfile.TemporaryDirectory() as temp:
    dst = Path(temp) / "system/prefs"
    shutil.copy(root.parents[1] / "rust-toolchain.toml", temp)
    for name in ("kernel", "runtime"):
        (Path(temp) / name).symlink_to(root.parents[1] / name)
    for name in ("src", "tests", "vectors"):
        shutil.copytree(root / name, dst / name)
    for name in ("Cargo.lock", "Cargo.toml"):
        shutil.copy(root / name, dst)
    store = dst / "src/store.rs"
    original = store.read_text()
    for name, suite, test, old, new, marker in cases:
        assert original.count(old) == 1
        store.write_text(original.replace(old, new))
        result = subprocess.run(
            ["cargo", "test", "--locked", "--test", suite, "--", "--exact", test],
            cwd=dst, env=dict(os.environ, CARGO_TARGET_DIR=temp + "/target"),
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=90)
        if result.returncode != 101 or f"test {test} ... FAILED" not in result.stdout or marker not in result.stdout:
            raise SystemExit(f"{name}: unexpected outcome\n{result.stdout}")
        print(f"caught {name}: {test} ({marker})")
