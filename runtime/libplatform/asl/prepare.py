"""Compose the CLI variant in a build directory, leaving L06-1 untouched."""
import hashlib
from pathlib import Path
import subprocess
import sys

pin = "be4a5bce2526ce4937b3e1a6479133b70f9bf170"
here = Path(__file__).resolve().parent
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)


def source(name, digest):
    path = here.parent / "src" / name
    if path.exists():
        data = path.read_bytes()
    else:
        data = subprocess.check_output(
            ["git", "show", f"{pin}:runtime/libplatform/src/{name}"], cwd=here)
    if hashlib.sha256(data).hexdigest() != digest:
        sys.exit(f"L06-1 {name} changed; review CLI integration before rebuilding")
    return data.decode()


header = source("platform.h", "0878c572ea0a032ef15fd083ecb5d3291cbcc93793426eb52fa857fadd428b55")
src = source("simple.c", "bbbc4a4170ed8e125c9ff3c41138928ec16a348b44d7c637ccdd8d2808a71515")
src = src[:src.index("/* ---- ASL: stub")]
src = src.replace("  char local[256];", "  int asl_level;\n  char local[256];")
src = src.replace("static void format(", '#include "decimal.h"\n\nstatic void format(')
src = src.replace("    switch (c) {", """    switch (c) {
    case 'f': case 'e': case 'g': case 'F': case 'E': case 'G':
      decimal(b, va_arg(ap, double), c, width, prec, left, zero, plus, space, alt);
      continue;""")
src = src.replace("Floating point is not supported: %f\n * and friends print the conversion text itself (\"%f\") rather than a number.", "CLI adds f/e/g.")
src = src.replace("floating point, %n", "%n")
(out / "platform.h").write_text(header)
(out / "simple.c").write_text(src + '#include "delivery.h"\n')
