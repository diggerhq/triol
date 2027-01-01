# U10 AppKit appearance and images

`frameworks/AppKit/appearance/` — NSAppearance (light and dark), semantic system colors, NSColor, NSFont, NSImage with bitmap reps, templates and named images, a PNG decoder, and Tirol's own symbol set for SF Symbols names. Original code; no Apple artwork, palette values, fonts or glyphs.

## Check

```sh
frameworks/AppKit/appearance/check.sh                 # CI: needs clang and libobjc4 (GNUstep)
OBJC_LIBS='-L<dir> -Wl,-rpath,<dir> -lobjc' ./check.sh  # other libobjc location
ARTIFACTS=<dir> ./check.sh                              # keep rendered scenes and grades
```

It builds with a stub Foundation root (`tests/`), runs unit tests, checks each trap, renders a scene in Aqua and DarkAqua and grades both with `grade.py` against `roles.json`, then runs two negative controls that must fail.

## What is here

| Piece | Behaviour |
|---|---|
| `NSAppearance` | Aqua, DarkAqua, VibrantLight, VibrantDark by name; high-contrast names return nil (system-only). Drawing appearance falls back to the host's system appearance (`U10SetSystemAppearance`). `bestMatchFromAppearancesWithNames:` matches exact name, then light/dark family. |
| `NSColor` | sRGB colors and 32 dynamic semantic roles resolved at draw time. `catalogNameComponent` is `System`, `colorNameComponent` the role. Components of a dynamic color trap (the Mac raises). `colorWithAlphaComponent:` on a role stays dynamic. |
| `NSFont` | System, bold, weighted, monospaced, user and label fonts; Tirol family names; proportional placeholder metrics. No glyphs or layout. |
| `NSImage` | Bitmap reps, best rep per scale, `name.png` + `name@2x.png` as one image, `*Template` names as templates, `setName:` registry, `initWithContentsOfFile:`. `drawInRect:` draws raw pixels; `U10DrawImageTinted` tints templates (the hook for U03 controls). |
| PNG | Original DEFLATE and PNG decoder: stored, fixed and dynamic blocks, all filters, grey, grey+alpha, RGB, RGBA, palette with tRNS, 1–8 bit. CRC and Adler-32 checked; malformed input returns nil. |
| Symbols | 20 names (checkmark, xmark, plus, minus, chevrons, circle, square, magnifyingglass, info.circle, exclamationmark.triangle, folder, doc, star.fill, trash, gearshape) as Tirol's own vector glyphs, rasterised to 16 and 32 px template reps. Unknown names return nil. A few `NS…Template` system names alias to them. |

## Grading by role

`roles.json` (v0) states what each role must do relative to `windowBackgroundColor`: label and text contrast at least 7:1, secondary label, accent and link at least 3:1, the label ladder strictly decreasing, separator subtle (1.05–2.5), background light in Aqua and dark in DarkAqua, key roles different between the two, and template ink standing off the background in the `labelColor` role. It never compares against Apple pixel values.

Negative controls: a template drawn without tinting fails `TEMPLATE_UNTINTED`; a rendering that ignores the appearance fails `APPEARANCE_IGNORED`.

## Traps

Unimplemented paths print `T0 UNSUPPORTED 0 <what>` on stderr and exit 77: `png_interlaced`, `png_depth16`, `image_decode_<ext>` (TIFF, JPEG, PDF, ICNS, HEIC, GIF, BMP), `asset_catalog_car`, `named_system_image`, `nscolor_components_of_dynamic`, `nscolor_set_stroke`, `draw_without_context`, `image_rep_kind`. The launch number is 0 until the runtime wires the trap to the kernel record.

## Not yet

Guest run and reference-profile grading, `.car` asset catalogs, text drawing and real font outlines, color spaces and `colorUsingColorSpace:`, block-based `colorWithName:dynamicProvider:` and `performAsCurrentDrawingAppearance:`, vector (PDF) reps, symbol configurations (point size, weight, scale). See the PR report for proposed children.
