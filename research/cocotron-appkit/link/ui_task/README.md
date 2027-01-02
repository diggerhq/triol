# SwiftUI view tasks

Ghostty 1.4.0 arm64 has six strong SwiftUI ordinal 22 imports for view
tasks. Slots 1541–1543 and 1687–1689 each cover a ViewModifier conformance
descriptor, metadata accessor and nominal descriptor. None is in #889
676f6412's source groups. The weak macOS 26.4 variants ending in Modifier2
are distinct and remain outside this group.

## Shared build

Add ui_task/Tasks.swift to the SwiftUI module, ui_task/Host.swift as a
separate Linux client with -parse-as-library, ui_task/TaskDemand.swift
to the ARM64 consumer, and ui_task/imports.txt to the measured group.
No patches or additional support exports. Keep the existing Swift
concurrency provider. With just this addition to #889's transition
profile the expected counts are (654, 165, 627, 4). Measure the linked
fixups in the shared build.

## Caller and layout

Ghostty 83fb9562 SurfaceView.swift uses an initial task and a task keyed by
the resize overlay's size. On the older path, the caller initializes the
fields directly. At 0x1000f789c–0x1000f78c8 it obtains plain metadata,
reads the priority offset at +0x14 and stores the closure pair at zero.
At 0x1000f7ba4–0x1000f7bd8 the keyed form stores the size at the offset
from +0x28, priority via +0x24 and the closure at zero. At 0x100003670
the keyed metadata accessor receives type and Equatable witness.
The field-offset vectors therefore begin at word 2 and word 4 respectively.
The checker verifies these vectors and field types in the generated IR.
The opaque bodies keep the client's references to both conformance
descriptors. A concrete Never body instead produced a direct plain
witness table reference with the diagnostic compiler.

## Behavior and limits

A host mounts or updates the root through the Tirol SPI ViewTaskSession.
View traversal collects work without launching it during list counting
or ordinary layout. A successful mount starts real Swift tasks with the
specified priority and actor isolation. A stable slot keeps its task,
including a completed one. A changed ID requests cancellation before
starting the replacement. Removal, unmount and owner destruction cancel
remaining tasks. Cancellation is cooperative. A host can retain the task
handles to await cleanup.

Identity uses root type, task traversal position, modifier type and ID.
This covers a fixed hierarchy like the resize overlay. Hosts must unmount
when replacing a subtree with a different identity at the same position.
No dynamic list reconciliation, guest executor or AppKit lifecycle wiring
is established here.

## Local verification

Run `python3 -IB research/cocotron-appkit/link/ui_task/check.py "$THIN"`
with Swift 6.4.2 and LLVM 21. It extracts the existing graph and modifier
dispatch into scratch, excluding geometry and platform leaves. The independent
Linux client uses main-actor actions and stream events to check ordering,
equal IDs, changes, cancellation and teardown. A build without ID cancellation
must fail. The ARM64 object diagnostic checks the exact caller names, the
provider and an omission build using retargeted Swift interfaces. It does
not perform SDK linkage or stage guest code.

Original Apache-2.0 implementation based on public Swift API shapes,
the existing Triol modifier graph and observations of the pinned caller.
