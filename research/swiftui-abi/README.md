# U14: SwiftUI ABI spike

Speculative. Built on E01's frozen corpus on main. Prerequisites E04 and L16 are not on main yet (see Status).

**Question:** which SwiftUI symbols, type metadata and witness tables do the corpus apps bind, and what should back a Tirol SwiftUI?

**Answer in one line:** 18 of the 34 E01 apps bind 2289 distinct SwiftUI symbols (8871 import sites), all from the one library `/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI`. We recommend a hybrid backing: render the view graph into a CALayer tree inside an NSView host, and embed real AppKit views for text input, menus and pickers, and tables and outlines.

## Files

| file | what |
|---|---|
| `binds.json` | every bind: symbol, kind, class (metadata / witness / code), owner type, member, protocol, feature, apps, weak-in |
| `runtime.json` | `_swift_*` runtime entry points imported by the same images, grouped by runtime feature |
| `SUMMARY.md` | generated tables: by kind, by feature with tickets, app-first plan, by app, most-bound owners, runtime |
| `features.json` | ordered feature groups (regexes over `owner.member:protocol`) and the ticket each maps to |
| `tools/binds.py` | original generator and verifier (Python stdlib plus the `swift-demangle` executable) |
| `tests/` | positive checks and negative controls |
| `check.sh` | test command; `--offline` needs only python3 and swift-demangle |

The list is reproducible. `./check.sh` refetches the 18 pinned archives with E01's `acquire.py`, re-inventories them into a temp directory with E01's `inventory.py`, and requires each detail to hash to E01's committed `detail_sha256` and all three outputs to regenerate byte for byte. Coverage is 100% by construction: the build fails on any bind without a feature (`NO_FEATURE`) and on any app whose detail differs from E01's (`DETAIL_HASH`). A test checks that the import-site count equals the sum of E01's committed SwiftUI totals.

## Demangling is checked, not trusted

`binds.py verify` runs four checks on every bind:

1. **Symbol:** `swift-demangle --remangle-new` must return the exact mangled name. A non-canonical spelling fails with `NOT_ROUNDTRIP`.
2. **Kind:** re-analysing the tree must give the recorded kind (`WRONG_KIND`).
3. **Owner node:** the recorded owner path is mangled again as a bare descriptor (`$s…Mn`/`Mp`), demangled, and must equal the owner subtree of the symbol's own tree (`WRONG_TYPE`).
4. **Owner spelling:** independent of which node the analyser picked, the owner's canonical mangling (from the Swift remangler) must be the whole symbol (`Mn`/`Ma`/`N`/`Mp`), must rebuild it (associated type descriptors `Tl`), or must be its prefix (everything else) (`WRONG_TYPE`). The only skips are 3 conformances of sugared `Optional` (`xSg…Mc`).

The negative controls in `tests/test_binds.py` each record a wrong type and must fail:

- a parent type instead of the nested type
- the protocol instead of the conforming generic type
- a struct recorded as an enum
- the wrong module (`SwiftUICore`)
- a foreign type that has lost its extension context
- a display name that disagrees with the path
- an analyser bug that consistently picks the protocol as a conformance's owner (passes check 3, caught by check 4)

Further controls: a non-canonical mangling, a wrong kind, a fake detail file and an unmatched feature key.

Verified with swift-demangle from Swift 6.0.3 (Debian trixie `swiftlang`, what CI installs) and 6.4.2 (nixpkgs). Both give identical output and 0 failures.

## Results

| class | symbols |
|---|---|
| metadata (nominal and opaque type descriptors, accessors, protocol, property and associated type descriptors) | 823 |
| witness (conformance descriptors, witness tables, associated and base conformances) | 286 |
| code (functions, statics, initialisers, accessors, method descriptors, enum cases) | 1180 |

- 472 owner types. `SwiftUI.View` alone has 322 symbols: its modifiers, bound as protocol-extension methods with opaque results.
- 131 opaque type descriptors. Apps see opaque result types only through descriptors and accessors, so the underlying types are ours to choose.
- No app binds `SwiftUICore` or `AttributeGraph`.

Features, in the order of `features.json`:

| feature | ticket | symbols | apps |
|---|---|---|---|
| view-graph | U15 | 185 | 17 |
| state | U15 | 230 | 17 |
| layout | U15 | 235 | 17 |
| appkit-hosting | U15 | 85 | 15 |
| commands | U16 | 33 | 4 |
| app-scenes | U15 | 104 | 9 |
| text | U16 | 135 | 17 |
| image-color-style | **unassigned** | 171 | 17 |
| shapes-effects | **unassigned** | 175 | 15 |
| controls | U16 | 339 | 14 |
| lists-navigation-presentation | U16 | 242 | 14 |
| input-focus-dragdrop | **unassigned** | 235 | 14 |
| animation | **unassigned** | 87 | 9 |
| accessibility | **unassigned** | 33 | 9 |

**Gap for the coordinator:** 701 binds (image and colour, shapes and effects, input, focus and drag-and-drop, animation, accessibility) fall under no v2 ticket. Only 1 app (fsnotes, 2 binds) runs without them. U15 and U16 as written cover 1588 binds.

App-first plan (union of binds per app, cheapest first): fsnotes 2, iterm2 +98, monitorcontrol +66, stats +57, amethyst +97, netnewswire +93 (413 binds for 6 apps) … codeedit last (+282, 2289 total). The full table is in `SUMMARY.md`.

The same images import 180 `_swift_*` runtime entry points. The largest groups are reference counting (60), generic metadata and witness tables (39) and concurrency (32, in 16 apps). See `runtime.json`.

## Backing recommendation: hybrid

Evidence from the binds:

- `NSHostingView`/`NSHostingController` in 14 of 18 apps, and the `App` lifecycle in 6 (aerospace, codeedit, ice, maccy, whisky, xcodes-app). SwiftUI mostly lives inside AppKit windows, so the root must be an NSView.
- `NSViewRepresentable`/`NSViewControllerRepresentable` in 11 apps. We need a path to embed real NSViews in the SwiftUI tree regardless.
- Text input (`TextField`/`TextEditor`/`SecureField`) in 13 apps, menus and pickers in 11, lists, tables and outlines in 9.
- Shapes and effects in 15 apps, `Canvas` in 3, glass effects in 1 (ghostty).

Recommendation: an `NSHostingView` that owns a layer-backed NSView. The attribute graph (U15) computes layout and display lists, which render as a CALayer tree (M03). Text editing, IME, menus and pickers, and tables and outlines are embedded AppKit views (AppKit v2 tickets), using the same platform-view path that `NSViewRepresentable` needs. They are positioned by SwiftUI layout, not by Auto Layout (U07).

Rejected:

- **One NSView per SwiftUI view:** too heavy, and it does not match SwiftUI's layout, transition or effect semantics.
- **Pure layer rendering:** we would have to reimplement text editing, input methods, menus, tables and accessibility that AppKit v2 already has to provide.

OpenSwiftUI and OpenAttributeGraph (MIT) are cited as candidate architecture references for U15. This spike did not consult or import them; see `PROVENANCE.json`.

## Caveats

- **Frozen layouts:** SwiftUI is built with library evolution, so most types are bound by symbol, not layout. `@frozen` value types (for example `EdgeInsets`, `Angle`, `UnitPoint`) and enum payload layouts are inlined into apps. Their sizes and field offsets must be confirmed against an authorised Mac reference. This spike lists them but does not measure them.
- **Typeref strings:** runtime metadata in the apps (field records, typerefs) mostly references SwiftUI through symbolic references to the `Mn` imports counted here. Mangled-name strings that name SwiftUI types without an import are not counted.
- **Weak binds** are recorded per app (`weak_in`). They mark OS-version-gated API the app can run without.

## Status

- **Bind list and demangling controls: pass.** `./check.sh` runs on Linux with the Debian `swiftlang` package.
- **Guest gate: blocked/pending.** No corpus app has run against a Tirol SwiftUI; this spike is evidence for planning, not a passed gate.
- **Stubs:** E04 (PR #120, in progress) and L16 are prerequisites not on main. Nothing here depends on their code, but acceptance waits for them.

CI row (the coordinator owns `components.yml`):

```yaml
{ name: "U14 research/swiftui-abi", run: "research/swiftui-abi/check.sh", apt: "swiftlang 7zip bzip2" }
```
