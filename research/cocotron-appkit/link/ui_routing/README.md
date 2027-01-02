# URL actions and delegated drops

This host-only extension of the [image build](../ui_image/README.md)
adds 17 strong imports at Ghostty ordinal 22. The combined image supplies
479 of 654 strong names and four weak names. There are 175 strong names
remaining. The independently compiled ARM64 client needs all 17 names
and links directly to the restricted SwiftUI exports.

From research/cocotron-appkit use the same inputs as ui_image/check.py,
including UI_PAINT, FREETYPE_INCLUDE and FREETYPE_LIB. Keep the image
output and its sibling headers directory together. Supply the output of
[uti/check.py](../uti/README.md) in UTI_OUTPUT and a new work directory.

```sh
export UTI_OUTPUT
python3 -IB link/ui_routing/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$COLOR_DIR" "$HOST_DIR" "$IMAGE_OUTPUT" \
  "$scratch/routing"
```

The link checks 340 positive, nonweak imports, 462 bind sites and 2,543
rebases. UTType comes from the pinned Swift overlay at ordinal 13. A
forward declaration lets that module share the SDK's complete NSString
interface. Omitting the overlay breaks the client link. The checker
matches the five DropDelegate requirements to the references starting
at 0x100f3a650 in the pinned caller. The offsets from the protocol
descriptor are 24, 32, 40, 48 and 56.

The installed Foundation lacks Swift Foundation.URL. The ARM64 check
builds a narrow NSURL-backed Swift value and links its object privately
into this research image. It verifies URLWithString: and the item
provider conformance selector on the real Foundation binary. This does
not establish Foundation.URL ABI compatibility with existing clients.

### Shared Foundation

To drop the stand-in and use the Foundation from
[#857's shared build](../swift_foundation/README.md) instead, set
FOUNDATION_OUTPUT to that build's OUT. Also set FOUNDATION_INCLUDES to the
Clang module directories its module needs, joined with `:`. For example,
use `$PWD/link/swift_url:$PWD/link/swift_date/interop` for URL, Date
and AttributedString. `swift_url` holds the TirolURLInterop module.

In this mode no URL.o is built. SwiftUI compiles with `-I OUT` and links
OUT/Foundation as ordinal 6 in place of the SDK stub. That provider must
carry Foundation's install name and define every Foundation name the
client needs. SwiftUI must not export or send URLWithString:, and it
must not define any Foundation-owned `$s10Foundation` symbol; its own
extensions, such as the `AttributeScopes.SwiftUIAttributes` keys
(`$s10Foundation15AttributeScopesO7SwiftUIE…`), are SwiftUI's
(`shims.foundation_owned`). Every Foundation bind
must be at ordinal 6. The strict client links OUT/Foundation and binds
URL and Date metadata there; each group name is checked by the library it
binds to, not by ordinal. Dropping that provider must break the link
on both Date names.

Those interop modules declare their own narrow NSString, NSURL, NSDate
and other classes and types for #857's minimal sysroot. SwiftUI also sees
the SDK's AppKit and Foundation headers through ColorKit.h, Bridge.h and
`ui_routing/Routing.h`, so Clang rejects the two as different definitions.
`ui_routing/shims.py` therefore copies each FOUNDATION_INCLUDES directory
and rewrites every header there. The rewritten header imports
`<Foundation/Foundation.h>` and drops NS-named class interfaces, protocols,
typedefs, enums and externs. It keeps categories, helpers and module
names. Module maps named for an SDK module, such as `Foundation`, are
dropped. The SDK profiles have no Darwin module, so
swift_data/darwin's `Darwin` libc module is kept with its header
unchanged. Other module maps keep `header`, `export *`, `link` and
`requires` members (TirolCoding `requires objc`); any other member is an
error. A directory with headers and no module map, such as
`swift_string/shared`, is passed with `-I` only. The Swift references in Foundation.swiftmodule then resolve to
the SDK's single definition. `tests/test_foundation_shims.py` compiles
both forms on Linux. The narrow module reproduces the ARM64 error, and the
shim builds an object that calls an SDK-only method through the Swift
module. The ARM64 replay is the first build of this combination.

The Linux client uses Foundation.URL and actual byte payloads keyed by
media type. It tests action replacement, snapshot independence, handled
and discarded URLs, and both outcomes of an injected system handler.
No handler opens a URL. An unattached environment rejects requests.
A drop session mounts a single hit-tested subtree. It preserves provider
order, filters by offered type, prefers nested targets, keeps the previous
proposal on nil and consumes the drop before invoking its handler. Controls
cover rejected validation, cancellation, changed types, forbidden proposals,
failed delivery and reentrant delivery.

The ARM64 path queries NSItemProvider with UTType identifiers. Linux
uses exact media-type matches. No platform drag events, guest callback
execution or system URL launcher are claimed. This build stays outside
the guest and is separate from the typed label runtime.

### Selection and transitions

`--selection` (implies `--attributed`) adds [ui_selection](../ui_selection/README.md):
its sources, view.patch on the generated View.swift in both builds, its
Linux host and SelectionDemand.swift, six imports. `--transition` (implies
`--selection`) adds [ui_transition](../ui_transition/README.md): its
layout.patch and render.patch after ui_effects', its Linux host,
TransitionDemand.swift, five imports and three support exports. Both
need FOUNDATION_OUTPUT. The SDK replay of 676f6412 pins the shared
`--transition` fixups at 448 imports, 647 binds and 3677 rebases (SDK
SwiftUI 189eb210, strict client 77f948d8, 621 of 654 strong plus 4 weak).
`--selection` alone pins at 448 imports, 638 binds and 3633 rebases (SDK
SwiftUI 6f993192, strict client a585e0b7).

`--popover` (implies `--transition`) adds [ui_popover](../ui_popover/README.md):
Popover.swift, its Linux host, PopoverDemand.swift, five imports and one
support export, Edge's descriptor. No patches. `--transition` alone builds
exactly as before. Shared fixups: 452 imports, 673 binds and 3844 rebases
(SDK SwiftUI 46b5a23c, strict client db681832, 626 of 654 strong plus 4
weak).

### Ghostty's remaining groups

Each flag implies `--popover`; `--ghostty` selects all six. Coverage adds
each group's measured imports to the popover profile, so all six give
(654, 192, 654, 4): no strong Ghostty import is left. The SDK replay of
2050b705 pins the shared `--ghostty` fixups at 524 imports, 806 binds and
4379 rebases (SDK SwiftUI 71307734). Subsets stay unpinned. The Linux step
of `--values` compiles runtime/oslog/runtime.c and decode.c from the
repository root, so a source archive for it must include runtime/oslog.

| Flag | Layer | Imports | Shared-build additions |
| --- | --- | --- | --- |
| `--task` | [ui_task](../ui_task/README.md) | 6 | Tasks.swift, host, demand |
| `--mono` | [ui_mono](../ui_mono/README.md) | 2 | Monospaced.swift; text.patch after the attributed patch and render.patch on a private TextPlane.swift; demand. Its host runs inside the module, so only its own check runs it. |
| `--hover` | [ui_hover](../ui_hover/README.md) | 5 | Hover.swift, layout.patch after transition's, host; the client demands the View witness table (WP) instead of the conformance (Mc), and both are exported |
| `--values` | [ui_value_animation](../ui_value_animation/README.md) | 4 | ValueAnimation, Variadic and RuntimeLog sources; RuntimeLog.modulemap for SwiftUI and clients; two metadata accessors as support; Linux links runtime/oslog; Darwin takes `_os_log_create` from libSystem |
| `--safe-area` | [ui_safe_area](../ui_safe_area/README.md) | 5 | SafeArea.swift, layout.patch after hover's, host; one accessor as support |
| `--lifecycle` | [ui_lifecycle](../ui_lifecycle/README.md) | 6 | Lifecycle sources; private Structure.swift and Items.swift patched in `lifecycle-src` (the Linux work directory's `lifecycle` is the client; tests/test_routing_outputs.py); drawinghost.patch for the target; support.txt; OpenCombine from the ui_observation output on Linux; Combine for the strict client |

A combined Linux build of all six on this base passes all fifteen hosts: the
mono host is built in-module, and the other fourteen are built as separate
clients.
