"""Compile source mutations in disposable copies. Require the specific assertion."""
from pathlib import Path
import shutil
import subprocess
import tempfile


def kill(old, new, test, expected):
    with tempfile.TemporaryDirectory(dir="build") as tmp:
        work = Path(tmp)
        for directory in ("tests", "src"):
            shutil.copytree(directory, work / directory)
        for file in ("Cargo.toml", "Cargo.lock", "guest.rs"):
            shutil.copy(file, work)
        (work / "build").symlink_to(Path("build").resolve())
        src = work / "src/lib.rs"
        code = src.read_text()
        assert code.count(old) == 1
        src.write_text(code.replace(old, new))
        run = subprocess.run(["cargo", "test", "--release", "--locked", "--offline",
                              "--test", "link", test, "--", "--exact"],
                             cwd=work, text=True, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT)
        if run.returncode != 101 or expected not in run.stdout:
            raise SystemExit(run.stdout)
        print(test, "killed:", next(line for line in run.stdout.splitlines()
                                   if expected in line))


kill("let due = self.timer.expired(now);", "let due = false;",
     "lossy_stream", "lossy deadline seed")
kill("s.seq != self.rcv || ", "", "stale_stream", "stale stream corruption")
