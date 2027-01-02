# Isolate the first AppKit window

Run from research/cocotron-appkit with the pinned source tree, unwrapped
LLVM 21.1.8, an unstripped AppKit from the host experiment and a fresh path.

```sh
python3 -IB link/first_window.py "$scratch/src" "$scratch/app/AppKit" "$scratch/window"
```

This produces window.o only. It checks two exported classes and eleven local
method symbols. It does not verify dispatch, backend availability, linking
or guest execution. Removing the flushWindow method name in a scratch
symbol table must fail even with both class exports intact.

Once strict providers are available, link window.o as a macOS 11 ARM64
executable with chained fixups against AppKit, CoreFoundation, libobjc
and libSystem. Keep diagnostic dynamic-lookup images out of the guest.
Capture stderr and the exit code. The first missing trace narrows the
failure to startup, pool creation, application setup, deferred window
creation, ordering, display/flush or teardown. Codes 41 and 42 mean nil
application or window. Code 43 means the deferred window already reported
visibility or a number. Codes 44 and 45 mean ordering did not yield a
visible window with a positive number. Code 46 means orderOut failed to
clear visibility. Even exit 37 only checks the lifecycle. Verify pixels
independently. Pass `--present` to activate the app and enter its event loop
so the compositor can configure and map the window asynchronously. Capture
scanout after the dispatch trace. This mode stays in the event loop until
stopped. Use the default mode for lifecycle exit codes.

Cocotron 28b9a60d NSDisplay.m searches Backends for a loadable display
bundle. NSWindow.m asks that display for newWindowWithDelegate:. The base
display cannot supply it. A concrete window must also implement flushing.
This probe intentionally uses neither a SwiftUI view nor a Metal surface.
It cannot establish that Ghostty launches.

## Check a borderless view independently

From research/cocotron-appkit, compile the separate NSView test with the
same pinned source and unwrapped toolchain. Supply the AppKit and CoreGraphics
images to check the imported class and drawing symbols.

```sh
python3 -IB link/view_pixels.py build "$scratch/src" "$appkit" "$graphics" "$scratch/view"
python3 -IB link/view_pixels.py check "$capture/screen.ppm"
```

Between those steps, link view.o against strict AppKit, CoreGraphics, libobjc
and libSystem. Record the signed executable digest and verify signatures at
launch. Use the one-frame Tirol display and C05 ramfb with X01 at 2x.
Capture the QMP screendump at shutdown for each slide. Require the same
run to reach drawRect: (stderr trace `view: drew`), exit 37 and pass the
pixel check. Exit 45 means no draw with a current context. The checker
only compares bytes and cannot identify the process that produced them.

The view fills a 320 by 200 point blue field with a red upper-left corner
and a green lower-right corner. Unequal sizes expose flips, channel swaps
and scaling errors. The test client has no direct compositor calls.
