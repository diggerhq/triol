"""Content digest of selected paths in a checkout: sha256 over sorted
'<relpath>\\0<sha256>\\n' lines, where <sha256> is of the file bytes, or of
'symlink:<target>' for a symlink (not followed). '.git' is skipped.
Independent of git object format."""
import hashlib
import os
import sys


def entry(root, rel):
    full = os.path.join(root, rel)
    if os.path.islink(full):
        data = b"symlink:" + os.readlink(full).encode()
    else:
        with open(full, "rb") as fh:
            data = fh.read()
    return f"{os.path.normpath(rel)}\0{hashlib.sha256(data).hexdigest()}\n"


def digest(root, paths):
    lines = []
    for p in paths:
        full = os.path.join(root, p)
        if os.path.islink(full) or os.path.isfile(full):
            lines.append(entry(root, p))
            continue
        for d, dirs, names in os.walk(full):
            dirs[:] = sorted(x for x in dirs if x != ".git")
            for n in names + [x for x in dirs if os.path.islink(os.path.join(d, x))]:
                lines.append(entry(root, os.path.relpath(os.path.join(d, n), root)))
    lines.sort()
    return hashlib.sha256("".join(lines).encode()).hexdigest()


if __name__ == "__main__":
    print(digest(sys.argv[1], sys.argv[2:]))
