"""Content digest of selected paths in a checkout: sha256 over sorted
'<relpath>\\0<sha256 of bytes>\\n' lines. Independent of git object format."""
import hashlib
import os
import sys


def digest(root, paths):
    lines = []
    for p in paths:
        full = os.path.join(root, p)
        if os.path.isfile(full):
            files = [p]
        else:
            files = []
            for d, dirs, names in os.walk(full):
                dirs.sort()
                for n in names:
                    files.append(os.path.relpath(os.path.join(d, n), root))
        for f in files:
            with open(os.path.join(root, f), "rb") as fh:
                h = hashlib.sha256(fh.read()).hexdigest()
            lines.append(f"{f}\0{h}\n")
    lines.sort()
    return hashlib.sha256("".join(lines).encode()).hexdigest()


if __name__ == "__main__":
    print(digest(sys.argv[1], sys.argv[2:]))
