# U10-4-2: SF Symbol name demand

Which system symbol names the 34 pinned E01 apps ask for, and where each
name comes from. U10-4's symbol set (`frameworks/AppKit/symbols/`) can be
checked against `names.tsv`.

| File | What |
|---|---|
| `names.tsv` | 275 system symbol names, ranked by app count (then name). `sources` is the union of source kinds; `app_sources` cites every app with its kinds, e.g. `fsnotes:storyboard+objc-call`. |
| `apps.tsv` | Per app: distinct names in total and per kind, call sites where no literal was recovered (`dynamic_sites`), custom symbol sets, unreadable files. |
| `custom.tsv` | 49 custom symbol sets that apps ship in their own `Assets.car` (codeedit 16, iina 30, netnewswire 3). These are app resources, not system demand, so they are not in `names.tsv`. |
| `tools/` | `demand.py` (driver), `nib.py`, `car.py`, `calls.py` (extractors), `fixture.py` (planted app). |

## Source kinds

| Kind | Read from | Names |
|---|---|---|
| `storyboard` | `NSCustomResource` with catalog `system` in a compiled nib under `*.storyboardc/` | 46 |
| `nib` | the same in any other compiled nib (NIBArchive or keyed archive) | 25 |
| `objc-call` | literal name argument of `+[NSImage imageWithSystemSymbolName:accessibilityDescription:]` (and the `variableValue:` variant) at arm64 call sites, including Swift callers that bridge a String and one level of wrapper function | 180 |
| `swiftui-call` | literal String passed to SwiftUI `Image(systemName:)` | 104 |

A name counts once per app and kind. 79 names are asked for by two or more
apps. 24 apps ask for at least one name; the other 10 ask for none: the 7
command-line tools (no UI) plus finicky, hammerspoon and textmate, which
neither call either API nor reference a system symbol from a nib.

## The apps without literal names

U10-4 (#328) found names for 17 of the 19 apps that reference the selector
(its `names.tsv` lists 15: alttab, hiddenbar, ice and lulu are absent). With
this scan every one of the 19 has literal names except at one call:

| App | Finding |
|---|---|
| alttab | Names go through a compiler-generated Swift thunk for `NSImage(systemSymbolName:accessibilityDescription:)` that takes the name as a String parameter. Following calls into the thunk gives 5 names (`xmark`, `heart.fill`, ...); 5 calls pass a variable. |
| hiddenbar | Same pattern as alttab: 5 names through the thunk, 8 calls with a variable. |
| lulu | A C helper `symbolImage(NSString *name, ...)` wraps the selector. One call passes a literal (`heart.fill`), 2 pass a variable. |
| ice | No literal reaches the selector: both sites bridge a String variable selected in a `switch` (jump table), so the names are dynamic. Its 6 names come from `Image(systemName:)`. |

So "the 2 apps with no literal names" were wrapper functions, not missing
demand, except ice, whose selector names are dynamic.

Other dynamic sites (`apps.tsv`) are names from variables, tables or
interpolation. The largest is iterm2 (49 sites): it embeds a table of SF
Symbol names for a picker, so names such as `latch.2.case.fill` that U10-4's
nearby-literal heuristic picked up are real strings in the binary but not
literals at a call; they are not in `names.tsv`.

## Negative control

`tools/fixture.py` builds a fixture app from scratch: `fixture.storyboard` in
a compiled storyboard and `fixture.swift` as a Swift literal passed to
`Image(systemName:)` from a synthetic arm64 Mach-O.

```
$ python3 -I tools/demand.py fixture
ok fixture.storyboard (storyboard)
ok fixture.swift (swiftui-call)
$ python3 -I tools/demand.py fixture --disable nib      # exit 1
MISSING fixture.storyboard (storyboard)
ok fixture.swift (swiftui-call)
$ python3 -I tools/demand.py fixture --disable calls    # exit 1
ok fixture.storyboard (storyboard)
MISSING fixture.swift (swiftui-call)
```

## Reproduce

```
./check.sh --offline   # unit tests and the negative control
./check.sh             # also fetch the pinned archives (sha256-checked) into
                       # $TIROL_V2_CACHE and require the tables to match (DRIFT <file>)
python3 -I tools/demand.py          # regenerate the tables
```

The archives come from E01's `corpus.json` via E01's `acquire.py`; they are
extracted to a temp directory and deleted. The full run takes about 90 s.

## Limits

- Call sites are read by a linear constant propagator, not a decompiler: a
  name is reported only if it is a constant in the argument register at the
  call, so names are missed, not invented. Missed on purpose: ternaries
  (`csel`), names in tables, wrappers that are Objective-C methods, and more
  than one wrapper level. netnewswire's `star` (found by U10-4) is likely one
  of these; not confirmed.
- Only arm64 slices are read; a Mach-O without one is skipped.
- Not scanned: AppIntents `systemImageName`, `NSImage(named:)`,
  `UIImage`-style APIs, and names in plists or JSON.
