# SwiftUI lifecycle and publisher delivery

Ghostty 1.4.0 ARM64 (45580c2b) has six strong ordinal 22 imports missing
from #889 at 676f6412. The exact names are in imports.txt. The chained
slots and GOT addresses are

| Slots | First address | SwiftUI provider |
| --- | --- | --- |
| 1631–32 | 0x100f7c7e0 | SubscriptionView descriptor and View conformance |
| 1734–35 | 0x100f7cb18 | _ValueActionModifier descriptor and ViewModifier conformance |
| 1768–69 | 0x100f7cc28 | _AppearanceActionModifier witness table and descriptor |

The app instantiates generic types in place. There are no extra onAppear,
onDisappear, onChange or onReceive method imports in this group. Pinned
Ghostty source 83fb9562 uses the one-value change handler for command
palette selection, appearance callbacks for the update badge, and a
NotificationCenter publisher filtered by sender for InspectorView.
Ghostty symbols at 0x100015a14 and 0x100015cc8 specialize SubscriptionView
with NotificationCenter.Publisher first and view content second.

## Tests

From research/cocotron-appkit/link with Swift 6.4.2, LLVM 21, GNU patch,
the pinned thin main and the local U13 Sources git tree used by combine.py

```sh
work=$(mktemp -d)
git show 2a15e76c:research/cocotron-appkit/link/ui_host/Host.swift > "$work/Host.swift"
git show 12781bd1:research/cocotron-appkit/link/swift_foundation/notifications/Notifications.swift > "$work/Notifications.swift"
python3 -IB ui_lifecycle/check.py "$THIN" "$work/Host.swift" --notifications "$work/Notifications.swift"
```

The checker builds the pinned OpenCombine sources with their C++ helpers
on Linux. It uses the existing dispatch protocols and generic bodies with
unrelated geometry and text leaves removed and a test-only target node.
The hosting test uses the CPU part of the patched HostingRoot. With
--notifications it builds #867 in a separate host module and checks actual
sender filtering, replacement, repeated snapshots and disposal. The ARM64
object check uses retargeted open Swift interfaces, omits Structure.swift
because its reflection SPI is private, and checks six public definitions
and all six optimized consumer references. Three additional metadata names
in support.txt are for that consumer only. No app binary is executed.

## Shared routing recipe

Keep shared routing edits with its owner. For each Linux and ARM64 build

1. Add Lifecycle.swift and LifecycleSession.swift to the existing SwiftUI
   sources. Copy the original ui_structure/Structure.swift and
   ui_items/Items.swift to fresh scratch files for each build. Replace
   their paths in sources and extra respectively. Apply structure.patch
   and items.patch from that scratch directory with patch -p1 -F0.
2. For the target only, apply drawinghost.patch with the same flags after
   ui_image generates DrawingHost.swift. The Linux routing build omits
   that file. Keep Host.swift as a separate Linux test executable with
   -parse-as-library. NotificationHost.swift is standalone only.
3. The target already takes the observation output and native Combine.
   For Linux add -I "$OBS/linux" -I "$OBS/COpenCombineHelpers/include"
   -L "$OBS/linux" -lCombine -Xlinker -rpath -Xlinker "$OBS/linux" to the
   library and all its clients. OBS is the existing ui_observation output.
4. Include LifecycleDemand.swift in the optimized client. Add imports.txt
   to the measured group, then add support.txt to names and demand outside
   the count. The client also needs Combine.Publisher's protocol descriptor
   from Combine. Expected coverage after transition is (654,165,627,4)
   or (654,170,632,4) after #889 popover at 86c1e93d. Leave fixups unpinned
   until the shared SDK replay measures them.

A separate scratch Linux build using ui_transition.check.sources, the
selection patch, the two structure patches and the pinned Combine library
passed lifecycle, transition, selection, routing, effects and items clients.
The full Darwin link, binary field offsets, AppKit draw path and live
window lifecycle remain unverified.

## Behavior and limits

One LifecycleSession per hosting root reconciles mounted effects after
traversal. Standalone graph inspection and count queries have no side
effects. A successful raster commits the draw frame. Failed rasterization
keeps the previous mount. An explicit unmount or release tears it down.
Callbacks may synchronously enqueue another frame. Removed subscriptions
are released before disappearance actions run. A publisher with class
identity or equality keeps its existing sink and updates the callback.
Other value publishers resubscribe on redraw, so a replaying non-Equatable
value publisher may deliver again. Use a serialized UI context for redraw
and delivery. No thread hopping or window visibility scheduler is supplied.

Identity follows the root type, tuple index, conditional arm, erased type,
ForEach key and IDView ID, with positional matching within a scope. Supply
unique collection IDs. Other custom containers that reorder unkeyed
siblings can reuse positional state. Only the observed onChange overload
is implemented. Private SwiftUI graph layout is outside this experiment.

Original Apache-2.0 implementation based on public API shapes, repository
dispatch contracts, pinned import evidence and Ghostty caller observations
(MIT). Tests use the pinned OpenCombine tree (MIT) in scratch. No SDK,
third-party source or application binaries are included.
