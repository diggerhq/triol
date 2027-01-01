# I02: Darling's userland for Tirol (spike)

Step one of I02: measure how much of Darling's userland builds as arm64 Mach-O,
from a pinned upstream commit, reproducibly. Nothing from Darling is committed
here: only the build script, the tooling and the resulting table.

| File | What |
|---|---|
| `build.sh` | Fetches darlinghq/darling at `DARLING_REV`, its submodules minus `skip.txt`, configures `COMPONENTS=cli` with `DARLING_ARCHS=arm64`, builds with `ninja -k 0` (keep going), writes `inventory.json` |
| `run.sh <out>` | Runs `build.sh` in `debian:trixie` with Darling's own `debian/control` build deps |
| `inventory.py` | Original Mach-O header reader: slices, file type, install name, deps, re-exports |
| `table.py` | One row per arm64 dylib: source submodule + revision, detected licence, Tirol status |
| `verify.py` | Rejects any table row the build does not reproduce |
| `check.sh` | Offline self-test (positive + negative control); with `RESULTS=<out>` also verifies `table.json` |
| `table.json`, `TABLE.md` | The measured table |

Reproduce:

```sh
./run.sh /tmp/i02                        # build (hours on 16 cores)
python3 -I table.py /tmp/i02/inventory.json /tmp/i02/src/darling /tmp/i02/logs/submodules.txt table.json
RESULTS=/tmp/i02 ./check.sh
```

Darling builds arm64 Mach-O on an x86_64 Linux host with its bundled clang
driver setup and ld64 (cctools-port); no Mac is involved.

## Stubs

I02 needs I01, L04 and C05, which are in flight. Until they land:

- **L04 libsystem_kernel**: not available, so Darling's own bottom
  (`libsystem_kernel` emulation calling darlingserver) is what this build links
  against. Replacing it is step two. Rows say `loads_on_tirol: blocked`.
- **C05 user-mode startup**: not available, so no dylib is loaded on a Tirol
  guest yet and no G3 CLI is run. Rows say `g3_cli: blocked`. Nothing is
  marked as loading or passing by reasoning alone.
- **I01 import pipeline**: not available, so licences are `detected` from each
  source tree's licence file, not an SPDX per-file scan, and there is no
  PROVENANCE.json for Darling yet (it is not imported, only fetched at a
  pinned revision to build).
