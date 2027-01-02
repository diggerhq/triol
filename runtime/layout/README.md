# L03: system library and framework layout

Generates the guest's `/usr/lib`, `/System/Library/Frameworks` and
`/System/Library/PrivateFrameworks` tree from E04 demand: one thin arm64
`MH_DYLIB` per install name with its current and compatibility version,
umbrellas that re-export sub-libraries (`LC_REEXPORT_DYLIB`), framework bundles
with `Versions/Current`, top-level symlinks and `Resources/Info.plist`, and one
export for every name a corpus app binds. A name with no implementation is a
trapping stub (`imports.stubs`): it never returns.

## Result (host, 2027-01-01)

- 198 images (102 framework bundles, 7 umbrellas incl. nested Accelerate → vecLib),
  14,597 exports, reproducible `MANIFEST.tsv`. Built in a temp dir, never committed.
- Model loader (`tests/loader.py`, test-only stand-in for L02): all 34 E04 apps
  bind all 67,889 demanded (library, symbol) binds, the E04 total. The 234
  `@weak-lookup`/`@dynamic-lookup` rows are flat lookups, not a system library, and are skipped. All 7 G6 tools bind.
- Negative controls: dropping one export fails exactly E04's app set for it (8
  cases: umbrella, nested umbrella, libc++ → libc++abi, CoreServices sub-framework,
  Swift overlay, G6-only, private framework, ObjC class); a weakly imported name
  does not fail the apps that import it only weakly; a missing re-export, a too-low
  compatibility version, a wrong `LC_ID_DYLIB` and a missing `Versions/Current` all
  fail; a stub that returns is caught.
- **Not yet evidence for the gate.** The ticket needs a guest run: PENDING on L02
  (guest dyld, PR #218) and kernel handling of `abort_with_payload`. G8 is BLOCKED:
  the project-owned AppKit app needs a Mac build.

## Stubs

Every stub runs one shared original sequence per image (`facts/structure.json`
`trap`): write `tirol: unimplemented <symbol> (<install name>)` to fd 2, then
`abort_with_payload(6, 0x7f, "stub", 4, <symbol>, 0)` (the call and code L02's
dyld uses for unsupported mechanisms, reported as `T0 UNSUPPORTED <launch>
dyld_stub`), then `exit(134)` forever. Data names (ObjC classes and ivars, Swift
descriptors and metadata, `k…`/`NS…Key` constants, well-known globals) are
zero-filled `__DATA` storage: reading one cannot trap, the first call through it
(`objc_msgSend`, `CFRetain`, …) does. `--provider INSTALL=OBJ` links a real
implementation into an image; its defined names are exported and not stubbed.

## Files

| Path | What |
|---|---|
| `facts/structure.json` | Hand-written: umbrellas, sub-library placement (regex per sub), bundle ids, trap. Basis: inferred |
| `vectors/versions.json` | Per install name: highest compat demanded (per app too), highest current linked, apps that load it; from E01 detail |
| `vectors/weak.tsv` | (library, symbol) pairs an app imports only weakly |
| `vectors/layout.json` | Plan summary: every image, versions, re-exports, bundle, export count and hash |
| `tools/versions.py` | E01 detail → `versions.json`, `weak.tsv` (`--check` for drift) |
| `tools/layout.py` | `plan` (→ `layout.json`, `--check`) and `build OUT` (→ `OUT/root`, `OUT/plan.json`, `OUT/MANIFEST.tsv`) |
| `tests/loader.py` | Test-only model loader: own Mach-O and export-trie reader, two-level binding through re-exports |
| `tests/check_layout.py` | All host checks below |

## Commands

```sh
runtime/layout/check.sh                          # plan drift + host checks (~8 min)
runtime/layout/check.sh --quick                  # two drop controls instead of eight
TIROL_E01_DETAIL=/tmp/detail runtime/layout/check.sh   # also re-derive versions from E01
python3 -I runtime/layout/tools/layout.py build /tmp/tree [--drop LIB:SYM] [--provider LIB=OBJ]
```

E01 detail: `cd research/v2-targets && python3 -I tools/acquire.py && python3 -I tools/inventory.py --out /tmp/detail`
(about 580 MB download, cached outside Git).

## Limits and unknowns

- Umbrella membership, sub-library placement and bundle identifiers are inferred.
  Two-level binding does not depend on placement (apps name the umbrella), but
  `dlsym` by sub-library path and `NSBundle` lookups do. Needs a reference dump.
- Code/data classification is a name heuristic; see PROVENANCE.json.
- Sub-libraries no app loads directly get compat 1.0.0 and the umbrella's current version.
- `ld64.lld` writes 0.0.0 versions into `LC_REEXPORT_DYLIB`; dyld treats that as "any".
- Symbols E04 records only as undefined (`undefined-only.tsv`, e.g. Swift force-load markers) are not exported.
