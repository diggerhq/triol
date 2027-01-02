"""Generate a local replacement translation unit from the exact Darling input."""
import hashlib
from pathlib import Path
import sys

PIN = "1a7ac62836c1df482fd9482da9714021f281444bc7b79664377b63903e18dc02"
BODY = """    (void)profile;
    (void)flags;
    (void)parameters;
    if (errorbuf) {
        *errorbuf = strdup("Tirol: sandbox policy installation unsupported");
        if (!*errorbuf) {
            errno = ENOMEM;
            return -1;
        }
    }
    errno = ENOTSUP;
    return -1;
"""


def pinned(path, digest):
    data = Path(path).read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"unexpected source revision: {path}")
    return data.decode().splitlines(keepends=True)


def generate(lines):
    # Keep the original signature, braces, includes and all other definitions.
    return "".join(lines[:323]) + BODY + "".join(lines[329:])


if __name__ == "__main__":
    source = pinned(sys.argv[1], PIN)
    with Path(sys.argv[2]).open("x") as out:
        out.write(generate(source))
