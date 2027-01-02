"""Require the exact Foundation module in the compiler's dependency trace."""
import json
from pathlib import Path
import sys

trace, expected = map(Path, sys.argv[1:])
loaded = {Path(p).resolve() for p in json.loads(trace.read_text())["swiftmodules"]
          if "Foundation.swiftmodule" in Path(p).parts}
if loaded != {expected.resolve(strict=True)}:
    raise SystemExit(f"unexpected Foundation modules {loaded}, expected {expected}")
