#!/bin/sh
# Fetch just the repository needed for one report. Use an empty scratch directory.
set -eu
cd "$(dirname "$0")"
dir=${1:?usage: fetch.sh DIR FORK}
name=${2:?missing fork}
python3 -I - "$dir" "$name" <<'PY'
import json, pathlib, subprocess, sys
manifest = json.loads(pathlib.Path("forks.json").read_text())
fork = next(f for f in manifest["forks"] if f["fork"] == sys.argv[2])
if fork["kind"] == "tirol":
    sys.exit()
dest = pathlib.Path(sys.argv[1]) / "darling"
if fork["kind"] == "submodule":
    dest /= fork["path"]
else:
    fork = manifest["darling"]
def git(*args):
    return subprocess.check_output(["git", "-C", dest, *args], text=True).strip()
if not (dest / ".git").is_dir():
    dest.mkdir(parents=True, exist_ok=True)
    if any(dest.iterdir()):
        sys.exit(f"Refusing to overwrite {dest}")
    git("init", "-q")
    git("fetch", "-q", "--depth=1", fork["url"], fork["revision"])
    git("checkout", "-q", "--detach", "FETCH_HEAD")
if git("rev-parse", "HEAD") != fork["revision"] or git("status", "--porcelain"):
    sys.exit(f"Wrong revision or dirty tree: {dest}")
PY
