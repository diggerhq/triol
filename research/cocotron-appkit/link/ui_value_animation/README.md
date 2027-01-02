# Value animation, variadic trees and runtime issues

The pinned Ghostty 1.4.0 ARM64 slice (SHA-256 prefix 45580c2b) has the
four strong SwiftUI imports in imports.txt at ordinal 22. None occurs in
the other ui_* import lists at #889 commit 676f6412. There is no direct
import of View.animation(_:value:) in this slice.

## Reproduce

Use Swift 6.4.2 on Linux, Clang, GNU nm and llvm-nm. THIN is the verified
slice, COLOR is link/ui_color/Color.swift from 40ccccf0 and NUMERIC is
the ui_font Linux output containing libCoreGraphics.so and its module.
From research/cocotron-appkit run

```sh
python3 -IB link/ui_value_animation/check.py "$THIN" "$COLOR" "$NUMERIC/linux"
```

The checker uses ui_modifier's CPU graph with frozen direct values and
Transaction. An optimized independent Linux client must reference both
nominal descriptors and the animation conformance. Host.swift exercises
the public modifier, transaction isolation, ordered list and single
rendering, and the actual L10 record. The Linux log uses a C handle.
For the Objective-C ABI the checker uses swift_os's open-source Swift
interface preparation and builds an ARM64 Mach-O getter and independent
consumer. It checks the getter on both sides and the factory import.
These are symbol and behavior checks. No SDK rebuild, guest run, or
system graph layout equivalence is claimed.

## Integration for ui_routing

- Include ValueAnimation.swift and Variadic.swift after the modifier
  sources. Use ValueDemand.swift in the optimized consumer. The two
  support names outside the measured group are
  `_$s7SwiftUI13_VariadicViewO4TreeVMa` and
  `_$s7SwiftUI18_AnimationModifierVMa`. The existing items layer already
  supplies View.modifier. No patches to shared sources are needed.
- Add RuntimeLog.swift and LogDemand.swift to the respective builds and
  pass `-Xcc -fmodule-map-file=/absolute/path/to/RuntimeLog.modulemap`
  to Swift compilations including consumers. This reuses swift_os/Bridge.h.
  Darwin requires the retained Objective-C factory from swift_os_provider
  or an equivalent provider of _os_log_create. Linux needs PIC objects
  from runtime/oslog/runtime.c and decode.c. Only include the fourth
  import when the Darwin provider is present. Keep the C handle out of
  the Objective-C build.

## Scope

A CPU host calls ValueAnimationSession.update once per synchronous
traversal and passes the supplied environment to the root. Keep a session
per stable tree and replace it on structural reordering. Slots follow
visit order. Missing slots are pruned after a pass. A changed value scopes
the animation to its subtree unless disabled. Nil clears an inherited
animation on change. Initial and unchanged values preserve the caller's
transaction. There is no frame clock or automatic identity reconciliation.

Tree builds content once and passes flattened child snapshots to the
root in order. This local root protocol supports CPU composition only.
The sole measured tree name is the unconstrained generic descriptor.
Runtime issues use a process-lifetime log with local label choices
`com.apple.runtime-issues` and `SwiftUI`. L10's single-thread and capacity
limits still apply.

Original Apache-2.0 work using public API shapes, this repository's
view witnesses and logging bridge, and measured import names. No app,
SDK or generated binaries included.
