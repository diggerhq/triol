#!/usr/bin/env python3
"""Q04: bring the pinned codec sources into build/ through I01, then check the lock.

For each import/<name>.json:
  1. run `policy/imports/imports.py import --dest frameworks/ImageIO/build/third_party/<name>`;
  2. if I01 passes, the tree is usable (status "imported");
  3. if I01 fails *only* with LICENSE_NOT_ALLOWED for the licence ids listed for that
     library in import/pending.json (an allowlist gap the coordinator must close), the
     same pinned revision is fetched with I01's own fetch() into build/pending/<name>
     for host tests only (status "pending-allowlist"); anything else fails;
  4. the tree sha256 must equal the one frozen in import/lock.json.

Nothing here is vendored into Git. Exit 0 when every library is usable and matches
the lock, 1 otherwise. `--update-lock` rewrites import/lock.json (review the diff).
"""
import importlib.util
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
FW = os.path.dirname(HERE)
ROOT = os.path.abspath(os.path.join(FW, "..", ".."))
REL = os.path.relpath(FW, ROOT)
IMPORTS = os.path.join(ROOT, "policy", "imports", "imports.py")
ORDER = ["zlib", "libpng", "libjpeg-turbo", "giflib", "libtiff", "libwebp"]


def i01():
    spec = importlib.util.spec_from_file_location("i01_imports", IMPORTS)
    mod = importlib.util.module_from_spec(spec)
    sys.path.insert(0, os.path.dirname(IMPORTS))
    spec.loader.exec_module(mod)
    return mod


def main(argv):
    update = "--update-lock" in argv
    only = [a for a in argv if not a.startswith("--")] or ORDER
    with open(os.path.join(FW, "import", "pending.json")) as f:
        pending = json.load(f)["pending"]
    lock_path = os.path.join(FW, "import", "lock.json")
    with open(lock_path) as f:
        lock = json.load(f)
    mod = i01()
    bad = 0
    for name in only:
        spec_path = os.path.join(FW, "import", f"{name}.json")
        dest_rel = f"{REL}/build/third_party/{name}"
        p = subprocess.run([sys.executable, "-I", IMPORTS, "--json", "--root", ROOT, "import",
                            spec_path, "--dest", dest_rel], capture_output=True, text=True)
        try:
            res = json.loads(p.stdout)
        except ValueError:
            print(f"{name}: FAIL I01 gave no JSON: {p.stderr.strip()[-400:]}")
            bad += 1
            continue
        errors = res.get("errors", [])
        if res.get("ok"):
            status, tree = "imported", res.get("tree_sha256")
            if tree is None:
                with open(os.path.join(ROOT, dest_rel, "SPDX.json")) as f:
                    tree = json.load(f)["tree_sha256"]
            codes = {}
        else:
            allowed = set(pending.get(name, {}).get("licenses", []))
            codes = {}
            for e in errors:
                codes.setdefault(e["code"], set()).add(e.get("msg", ""))
            gap_only = set(codes) == {"LICENSE_NOT_ALLOWED"} and all(
                any(f"'{lic}'" in m for lic in allowed) for m in codes["LICENSE_NOT_ALLOWED"])
            if not gap_only:
                print(f"{name}: FAIL I01 errors beyond the recorded allowlist gap: "
                      + "; ".join(f"{c} x{len([e for e in errors if e['code'] == c])}" for c in codes))
                bad += 1
                continue
            with open(spec_path) as f:
                spec = json.load(f)
            into = os.path.join(FW, "build", "pending", name)
            subprocess.run(["rm", "-rf", into], check=True)
            mod.fetch(spec, into)
            for ex in spec.get("exclude", []):
                for r in mod.walk(into):
                    if mod.matches([ex["glob"]], r):
                        os.remove(os.path.join(into, r))
            files = mod.walk(into)
            tree = mod.tree_digest({r: mod.sha256(mod.read(into, r)) for r in files})
            status = "pending-allowlist"
        entry = {"revision": json.load(open(spec_path))["revision"], "tree_sha256": tree,
                 "status": status}
        if codes:
            entry["i01"] = {c: len([e for e in errors if e["code"] == c]) for c in codes}
        want = lock.get(name)
        if update:
            lock[name] = entry
            print(f"{name}: {status} tree {tree} (lock updated)")
        elif want != entry:
            print(f"{name}: FAIL lock mismatch: lock {want} observed {entry}")
            bad += 1
        else:
            print(f"{name}: {status} tree {tree[:12]}… matches lock")
    if update:
        with open(lock_path, "w") as f:
            f.write(json.dumps(lock, indent=1, sort_keys=True) + "\n")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
