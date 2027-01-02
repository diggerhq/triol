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
| `submodules.lock` | Commit of each of the 190 submodules; `build.sh` fails on any mismatch |
| `table.json`, `TABLE.md` | The measured table |

Reproduce:

```sh
./run.sh /tmp/i02                        # build (hours on 16 cores)
python3 -I table.py /tmp/i02/inventory.json /tmp/i02/src/darling /tmp/i02/logs/submodules.txt table.json /tmp/i02/logs/ninja.log TABLE.md
RESULTS=/tmp/i02 ./check.sh
```

Darling builds arm64 Mach-O on an x86_64 Linux host with its bundled clang
driver setup and ld64 (cctools-port); no Mac is involved.

## Result (arm64 measurement)

Darling `2e20fd3`, `COMPONENTS=cli`, `DARLING_ARCHS=arm64`, cross-built on Linux (debian:trixie, clang + Darling's ld64). One failed target:

- 885 Mach-O images, all with an arm64 slice; 398 of them are dylibs, bundles or dylinkers (the rows in `TABLE.md`).
- Failed: `src/external/darling-dmg/hdiutil` (`ld: library not found for -lDiskArbitration`), a tool outside the userland dylib set.
- Licence classes: permissive 56, strong copyleft 336, weak 6 (I01 scanner, top-level licence files).
- Link warnings: "arm64 function not 4-byte aligned" in Darling's `libsystem_kernel` syscall stubs, which Tirol replaces with L04.
- Loading on Tirol and the G3 CLIs: blocked on L04 and C05 for every row (see Stubs).

## Policy patch

Git LFS content is fetched only for `src/external/icu` (Unicode data).

`src/external/swift` ships 36 prebuilt Swift runtime and overlay dylibs,
unmodified from swift.org packages, through Git LFS. They are Apple-built
binaries, which Tirol does not take, so `build.sh` deletes them from the
scratch tree, skips their install step and lets configure go on with an
empty Swift dylib map for ld64. There is no Swift toolchain in the
build, so no Swift is compiled either. Anything that needs Swift shows up as
not built.

## Stubs

I02 needs I01, L04 and C05. I01 is merged: licences come from its scanner
(`policy/imports/imports.py`). L04 and C05 are in flight; until they land:

- **L04 libsystem_kernel**: not available, so Darling's own bottom
  (`libsystem_kernel` emulation calling darlingserver) is what this build links
  against. Replacing it is step two. Rows say `loads_on_tirol: blocked`.
- **C05 user-mode startup**: not available, so no dylib is loaded on a Tirol
  guest yet and no G3 CLI is run. Rows say `g3_cli: blocked`. Nothing is
  marked as loading or passing by reasoning alone.

### Optional Mach deadlines for the single-task guest

Use `I02_MACH_DEADLINES=1 ./run.sh /path/to/fresh-output` to select
Darling CoreFoundation’s existing Mach timer port for finite run-loop
deadlines. The default I02 build and its measured inventory stay unchanged.
The single-task Unix harness has no dispatch worker to wake a sleeping
run loop. This variant keeps main-queue dispatch and mode timers enabled.
It requires guest clock traps and one-shot Mach timer delivery. It does
not provide general dispatch workers or support arbitrary long waits.

For a scratch rebuild, run `python3 -I runloop_timeout.py PATH/CFRunLoop.c`
before compiling CoreFoundation. The tool checks both input and output
hashes and refuses a second transformation. Use a disposable checkout of
the revision in `submodules.lock`. To test without modifying that checkout,
run `python3 -I tests/deadline.py PATH/CFRunLoop.c` on the pristine file
with a C preprocessor installed. This checks branch selection and source
drift. Signed guest execution requires a separate replay.
