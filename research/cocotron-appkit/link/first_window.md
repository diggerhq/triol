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

## Select a built-in display for one frame

From the same directory, supply the combined diagnostic directory produced by
link/appkit.py (including its original AppKit.inputs and build objects).

```sh
python3 -IB link/tirol_display.py "$scratch/src" "$scratch/combined" "$scratch/display"
```

For an independent screen identity comparison use a second output path.

```sh
python3 -IB link/tirol_display.py --cg-screen-id "$scratch/src" "$scratch/combined" "$scratch/display-id"
```

Only this opt-in backend sets the screen's cgDirectDisplayID from
CGMainDisplayID(), which returns the first active display ID or zero.
Both builds check the presence or absence of that import and selector.
Keep the signed #817 baseline before testing the change. For a customized
backend add `-DTIROL_CG_SCREEN_ID` to its existing compile flags, keeping
keyboard and presentation options unchanged. Substitute only that object
in a fresh strict AppKit link. Compare exports and providers, then repeat
the signed cg and screen probes on both layouts. Require the same active,
online and main ID and mask and a matching NSScreenNumber. A nonzero mask
can reach WebCore's required renderer calls. Test optional discovery
before adopting this variant on systems without OpenGL.

The script rebuilds the pinned NSApplication.m constructor variant in scratch.
For a standalone executable, the main bundle path can be nil. Comparing
its extension then returns zero, the same value as NSOrderedSame. Skip
registration in that case so CoreFoundation never receives a null path.
For a present path the existing extension check and LSRegisterURL call
remain intact. The combined link uses `display/constructor.o`. In the strict CPU link
replace `nongl/constructor.o` with `display/cpu/constructor.o`. That object
retains the [non-GL edits](nongl.md) and adds the same nil check.

The script also changes the singleton allocation in a scratch NSDisplay.m,
preserving the denied-connection check, lock and subclass initialization.
It relinks the diagnostic with the hidden backend and C05 sender and checks
the export set, dependencies, local methods and every import. The only
additional binding is CGWindow's metaclass from CoreGraphics. Keep this
dynamic-lookup diagnostic out of the guest. Use the replacement objects
from the new AppKit.inputs in a separate strict provider replay.

The C05 harness in runtime/start/harness/display.rs has one 800 by 600
output at scale two. TirolDisplay exposes 400 by 300 points with the entire
frame usable. It keeps NSDisplay's cache and avoids asking CoreGraphics for
desktop panels or the main display height. This applies only to the fixed
capture harness. The window still submits a scale-one buffer, which the
compositor enlarges.

Add `--screen` to the first_window.py command with the new unstripped
AppKit to build a separate geometry probe. The old backend fails the host
method check. In the guest, expect `window: screen` before window creation.
Exit 47 means the main screen or count was wrong, 48 means a frame mismatch,
and 49 means the scale or backing conversion was wrong. The host checks
alone cannot verify these values.

TirolWindow accepts one integral frame up to 800 by 600 at scale one.
NSWindow queries isMiniaturized when updating the platform title. This
one-frame backend has no minimization support and reports NO even when
ordered out. The inherited CGWindow query raises an abstract-method exception.
It stores title and focus state locally. The first visible flush sends
premultiplied BGRA as XRGB over black. presentationStatus returns -1 before
submission, zero on acknowledgement or a sender error. Inspect the screen
separately. The harness captures at exit and cannot show later changes.
No title decoration, resizing, input, multiple windows or event loop has
been verified. Inherited abstract operations can still raise at runtime.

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

## Serial keyboard dispatch probe

Run `python3 -IB link/key_input.py "$scratch/src" "$scratch/keys"` with
the same pinned sources. Replace only the backend object in the strict
AppKit link with `keys/tirol_display.o`. Link `keys/key_input.o` as the
client using the same providers as the window probe. The client enters
the application loop without an argument. Use the native deadline
CoreFoundation build and a C05 kernel built with both `C05_DISPLAY=1` and
`C05_DISPLAY_INPUT=1`. Leave the default backend and client unchanged.

Send the single byte `q` on QEMU serial input. On each layout require
`key: run`, `key: down`, `key: up` in order and exit 37 from the same run.
The window checks its identity, key code, character, order and repeat flag.
Sending `x` must instead exit 42. Without input, bound the run externally
and require no key traces after `key: run`. A timeout alone proves nothing.

This single-window experiment polls one byte every 20 ms in the default
run-loop mode. It translates ASCII letters, space, CR, tab, backspace
and escape using the US virtual codes in frameworks/Carbon/guest/layout.py.
Other bytes are discarded. Each supported byte supplies one press and
release. This cannot model held keys, IME composition or keyboard focus
across applications. The test checks window dispatch only. The display
backend still publishes a single frame at shutdown.
