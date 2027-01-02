# Ghostty CoreDock dependency

Blocked on a desktop launcher service. Keep all three ordinal 9 imports
unresolved until the shell can answer and enact them. No provider is built.

Run with a Git checkout containing ghostty-org/ghostty v1.4.0
(83fb95624b0439ee660c2679b43b38c8b63769cd, MIT), Linux Swift 6.4.2,
Python 3.12, Clang and ld64.lld 21.1.8.

    python3 -B check.py /path/to/ghostty

The original host harness compiles the pinned QuickTerminal conflict,
hide and restore logic in scratch with test-only screen inputs and spies.
No Cocoa or guest execution. C05's TirolScreen returns frame for visibleFrame
(../tirol_display.m, ../first_window.m). With both at 400 by 300 points
and no preference, all five positions skip the calls. A 32-point left
inset exercises orientation, a single read, hide on conflict and restore
on release. This control does not establish a launcher exists. The separate
ARM64 strict link against frameworks/ApplicationServices/guest fails on
exactly the three names even though the full-frame branch skips them.

Ghostty macos/Sources/Helpers/Private/Dock.swift declares two Int32 output
pointers for CoreDockGetOrientationAndPinning, a Bool result for
CoreDockGetAutoHideEnabled and a Bool input with no status result for
CoreDockSetAutoHideEnabled. Orientation is top 1, bottom 2, left 3, right 4.
This caller ignores pinning. Do not infer pinning values from its zeroed
storage. Darling 2e20fd3d (GPL-3.0) ApplicationServices/HIServices/src/
HIServices.c lines 260, 320 and 548 are logging stubs with incompatible
prototypes. Exporting them cannot implement the operations.

## Integration dependency

X03 #199 fcb9a258 has an always drawn 64-pixel left launcher in draw.rs
and fixed hit testing in shell.rs over tests/x01_stub. It is absent from
main 500aa2e3. Neither X01 nor C05 exposes launcher policy to applications.
The shell owner needs a shared query and update endpoint for edge, pinning
and auto-hide, synchronized with work area, input and redraw. Verify pinning
against a permitted reference. The ApplicationServices owner can then wire
the three exports into the existing umbrella and test with two guest clients.
Require the second client to observe the first client's hide and restore,
verify frame changes and rail pixels, and reject a disconnected service.
A process-local flag cannot meet the cross-client or rendering requirements.
