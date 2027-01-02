# U10-3 dynamic colors and drawing appearance scope

`frameworks/AppKit/dynamic-color/` — the block-based half of U10's colors: `+[NSColor colorWithName:dynamicProvider:]`, `-[NSAppearance performAsCurrentDrawingAppearance:]`, and the per-appearance cache of provider results. Built over U10's appearance interface (`Appearance.h`, worker/U10 be094f3). U10 consumes the module; U03 controls draw through it. Original code.

## Check

```sh
frameworks/AppKit/dynamic-color/check.sh   # needs clang, libobjc4, libblocksruntime-dev
U10_DIR=<dir> ./check.sh                   # also build against a U10 checkout
ARTIFACTS=<dir> ./check.sh                 # keep the logs
```

It builds against `stub/` (the pinned U10 subset) and, when `../appearance` (or `U10_DIR`) holds U10's module, against the real U10 as well. In each mode: every check in `vectors.json` must print `ok`, a build with the override hook must pass too, each trap must exit 77 with its `T0 UNSUPPORTED` line, and each mutant build must fail its named check. Host clang `-fblocks` with libBlocksRuntime stands in for L09.

## Behaviour

| Piece | Behaviour |
|---|---|
| `colorWithName:dynamicProvider:` | Copies the block. Resolving runs it with the target appearance as argument and as current drawing appearance, at most once per appearance; later resolutions use the cached result. |
| Cache | Up to four appearances per color (U10 has four). Dropped by `U103InvalidateDynamicColors()` and whenever U10's system appearance changes. A provider that raises caches nothing. |
| `performAsCurrentDrawingAppearance:` | Sets the receiver as drawing appearance, runs the block, restores the previous one in `@finally`, so after a raise too. Nests. |
| Colors | `set`/`setFill`/`setStroke` resolve for the drawing appearance of the moment and hand the static color to U10. `alphaComponent` resolves; `colorWithAlphaComponent:` stays dynamic; `blendedColorWithFraction:ofColor:` resolves both sides. |
| `U103ResolveDynamicColor(c, a)` | Static color for `c` in `a` (nil: current). Static colors pass through; U10 roles go to U10. |

## Traps

`T0 UNSUPPORTED 0 <what>` on stderr, exit 77 (U10's `U10Unsupported`): `nscolor_provider_dynamic` (provider returned a dynamic color: a U10 role or another provider color), `nscolor_provider_nil` (nil provider or nil result), `nscolor_components_of_dynamic` (red/green/blue of an unresolved color), `nscolor_name_of_provider` (catalog or color name of a provider color).

## Negative controls

Test-only mutants, built by `check.sh` with `-D`: `U103_MUTANT_NO_RESTORE` (scope exit resets to the system appearance) fails `SCOPE_RESTORE`; `U103_MUTANT_NO_FINALLY` (no restore on raise) fails `SCOPE_RESTORE_ON_RAISE`; `U103_MUTANT_SHARED_CACHE` (cache ignores the appearance) fails `CACHE_PER_APPEARANCE`.

## Restore without the hook

U10 at be094f3 keeps the explicit drawing appearance private: `+currentDrawingAppearance` returns it or the system fallback. Restoring needs the explicit value, so this module reads an optional weak hook `U10DrawingAppearanceOverride()`. Without it, a current appearance equal to the system one counts as "no override", so after a scope the drawing appearance keeps following the system. Only an app that explicitly set the system appearance as its drawing appearance and then sees the system change differs; the hook build (`OVERRIDE_RESTORE`) covers that case.

## Not yet

Guest run; U10's own `U10ResolveColor` and `U10DrawImageTinted` calling `U103ResolveDynamicColor` for provider colors (a U10 change); provider chains (a provider returning a dynamic color); thread safety; `NSColorSpace` and `colorUsingColorSpace:` (Q02); view-level effective appearance (U03).
