"""Temporary link surface until L15-4. Never installed in the guest."""
from pathlib import Path
import subprocess
import sys

provider, declarations, output = map(Path, sys.argv[1:])
symbols = subprocess.check_output(["llvm-nm", "-gU", "-j", provider], text=True)
exports = set(symbols.splitlines())
# Only admit link-only additions also declared by the pinned X02 test SDK.
missing = {"_snprintf", "_unlink", "dyld_stub_binder"} - exports
if not missing.issubset(declarations.read_text().splitlines()):
    sys.exit("X02 test SDK changed")
print("Test-only libSystem additions:", sorted(missing))
output.write_text("""--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '/usr/lib/libSystem.B.dylib'
exports:
  - targets: [ arm64-macos ]
    symbols: [ %s ]
...
""" % ", ".join(repr(name) for name in sorted(exports | missing)))
