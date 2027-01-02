"""Select the pinned CoreFoundation Mach deadline path in an I02 scratch tree."""
import hashlib
from pathlib import Path
import sys

SOURCE = "5dbdbc487659d037569514a8cf786a8b813cc1709093e1e4ab5c7b1e90bc29e9"
RESULT = "2fbeb02825ca9419ac95f49e9347707baffba5da9da86f4f6f332a6dc6d9b1b7"
# Only the timeout context, setup, insertion, removal, wake and cleanup.
# Keep dispatch port registration (2407) and queue servicing (2671).
GUARDS = {2363: False, 2421: False, 2520: True, 2583: True, 2665: True, 2752: False}


def select(data):
    lines = data.splitlines(keepends=True)
    for number, native in GUARDS.items():
        expected = b"#if " + (b"" if native else b"!") + b"DARLING_NO_LIBDISPATCH\n"
        if lines[number - 1] != expected:
            raise ValueError(f"unexpected timeout guard at {number}")
        lines[number - 1] = b"#if %d /* Tirol Mach run deadline */\n" % native
    return b"".join(lines)


def apply(path):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != SOURCE:
        raise ValueError("expected pristine I02 CFRunLoop.c")
    output = select(data)
    if hashlib.sha256(output).hexdigest() != RESULT:
        raise ValueError("unexpected run-loop transformation")
    path.write_bytes(output)


if __name__ == "__main__":
    apply(Path(sys.argv[1]))
