# Safe-area layout and environment writes

Ghostty 1.4.0 ARM64 imports the five strong SwiftUI names in imports.txt
at ordinal 22, slots 1598, 1599 and 1783–1785. The original code here uses
public SwiftUI interface shapes, the pinned caller and the repository's
CPU view graph. No application or SDK implementation is included.

The About view calls the all getter at 0x100018bac and stores its x0
result at offset 0x18 followed by the edge byte at 0x20. TerminalView
calls container at 0x1000c96d8 and stores its result and an edge byte at
0x1000c9774 and 0x1000c9778. The hidden titlebar selects the top edge.
CommandPalette writes colorScheme through a writable environment key path.
The test checks both 64-bit getter returns and field offsets in the Linux
client. It does not verify Darwin metadata layout or guest execution.

## CPU behavior

Call the Tirol SPI `view.safeAreaRoot(container:keyboard:environment:)`
with nonnegative finite distances from the same outer bounds. Fit its node
against the full host proposal. Container and keyboard overlap by maximum
distance on each edge. An ignored region can reveal another reservation.
Each modifier passes the remaining reservations to its children. Repeating
a request therefore leaves the geometry unchanged. The host chooses the
distances. With no reservations the modifier is transparent.

The CPU layout expands a child only along axes where it accepts the larger
finite proposal. It moves placements and scroll targets together and keeps
the parent's proposed safe extent. This models the full-size terminal and
About background in left-to-right layout. It does not infer window insets,
track keyboard animation, or detect edge contact for arbitrarily positioned
descendants. The writer updates a child snapshot for both single and list
views and preserves depth and count.

## Run on Linux

Use the ui_transition toolchain and inputs with Swift 6.4.2, Clang, GNU nm,
patch, UI_PAINT at 80898dc0, FREETYPE_INCLUDE and FREETYPE_LIB. COLOR is
ui_color/Color.swift at 40ccccf0. NUMERIC is the ui_font output with
linux/libCoreGraphics.so. From research/cocotron-appkit run

```sh
python3 -IB link/ui_safe_area/check.py "$THIN" "$COLOR" "$NUMERIC/linux"
```

The checker first builds the #889 CPU stack including selection and
transition and requires all five names to be absent. It then checks the
patched provider, separate optimized client and IR, and runs the safe
area, selection, transition and layering clients.

## Shared integration on 676f6412

Append SafeArea.swift to the SwiftUI sources. Apply layout.patch with
`patch -F0 "$work/Layout.swift" "$safe/layout.patch"` immediately after
ui_transition/layout.patch. Build Host.swift separately on Linux. Add
SafeAreaDemand.swift to the optimized client, include imports.txt in the
measured group and add `_$s7SwiftUI30_EnvironmentKeyWritingModifierVMa`
to the client support exports and demand outside the measured group.
On this base alone the expected coverage tuple is (654, 164, 626, 4).
Recalculate when stacking other groups. No routing files are changed here.
