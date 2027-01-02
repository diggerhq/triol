# AppKit event dependencies on ARM64

Use the [combined AppKit build](appkit.md) without optional providers.
With LLVM 21.1.8, absolute paths and fresh output directories, run from
`research/cocotron-appkit`

```sh
python3 -IB link/hitoolbox.py "$scratch/src" "$scratch/work" "$scratch/engines" \
  "$scratch/relink" "$thin" "$scratch/events"
```

The pinned Darling HIToolbox sources stay in scratch (GPL-3.0-or-later
on the event implementation, see individual notices). The 15 units include
CarbonEventTargets, CarbonEventQueue, CarbonEventStream, CarbonEventLoop
and MacWindows. Two LP64-hidden QuickDraw declarations satisfy an unused
inline helper. Neither function may survive as an import. No forwarding
provider is added.

NSDisplay starts NSEventQueue, which installs a filter and begins reading
the event stream. Receiving events requires the CoreFoundation run loop
and the CoreGraphics event stream. The foreign window disposal import
is conditional on a window reference. Binding it does not establish that
the call is reachable on LP64.

The host link moves exactly 19 strong imports to AppKit dependency 8,
preserving 5,444 direct exports, the three reexports and Ghostty's 84 + 2
required AppKit names. Ghostty's own Carbon imports are separate.
AppKit has 508 attributed imports and 592 flat (one weak). HIToolbox
binds 103 CoreGraphics and nine CoreText names with 153 flat remaining.
Both strict links must fail. The two .inputs files record linker inputs
for independent comparisons. Never stage dynamic-lookup images in a guest.

## Optional process calls

Add `--processes` to the first command with a fresh output directory.
The baseline stays intact. The `processes/` subdirectory contains a
separate HIToolbox with the same 19 exports and 148 flat imports.
Five calls bind to HIServices, including ShowHideProcess and GetNextProcess.
Processes.cpp uses C++17 to preserve the four-question-mark signature
literal. Three bindings go to LSRunning.m and two to CoreGraphics.
LaunchServices retains 21 flat imports and HIServices retains six.
Combine the objects and export lists with the icon providers when
testing a shared stack to avoid duplicate install names.

This host check cannot establish visibility or enumeration in Tirol.
The pinned implementation reads /proc to enumerate processes. All
three diagnostic images must stay out of the guest.

## Separate queue test

With Rust available, build an isolated signed client and a three-unit
provider using link-time optimization. The second command requires a
real ARM64 I02 sysroot with CoreFoundation and libSystem.

```sh
repo=$(git rev-parse --show-toplevel)
bash link/queue/lto.sh "$scratch/src/darling" "$repo" "$scratch/queue"
bash link/queue/strict.sh "$scratch/queue" "$repo" "$sdk"
```

The first command checks 13 strong client bindings and 26 flat provider
imports. K08 must accept the client and reject an altered page. The
second requires 12 CoreFoundation and 14 libSystem bindings and the
same signed client bytes. Neither command runs the client. Only a
strictly linked stack is eligible for guest testing. Expected exit 37
checks retention, duplicate posting, class and kind filtering, priority,
FIFO ordering and removal. Exits 41 through 52 identify failures in
queue.c. This isolated test does not exercise mouse input or window delivery.

## Apple Events

The combined runtime comparison first stopped at `AEDisposeDesc`.
To isolate that dependency, reuse the [icon build](icons.md) without
optional file or type flags and the same pinned inputs as above.

```sh
python3 -IB link/apple_events.py "$scratch/src" "$scratch/work" "$scratch/engines" \
  "$scratch/relink" "$thin" "$scratch/icons" "$scratch/ae"
```

The script rebuilds the event baseline and adds Darling's descriptor,
handler and LaunchServices transport units. It extends the icon build's
CarbonCore objects with MixedModeCallable, CoreEndian, Aliases and Script.
The original scripts and tests live here. Keep the pinned upstream code
(including GPL-3.0-or-later AE sources, see individual notices) and all
build products in scratch.

| ARM64 image | Added strong bindings | Flat imports left |
| --- | --- | ---: |
| CarbonCore | none | 64 |
| AE | 13 CarbonCore | 84 |
| HIToolbox | 4 CarbonCore and 10 AE | 139 |
| AppKit | 2 CarbonCore and 6 AE | 584 |

Add `--resources` to the Apple Events command with a fresh output
directory to include the menu calls. MenuTracking.m looks up icons
with GetResource and Menus.c translates key codes with UCKeyTranslate.
The pinned Resources.cpp, ResourcesImpl.cpp and UnicodeUtilities.cpp
build as C++17. Include FileManager.cpp and Files.cpp only once when
combining with the file reference experiment. CarbonCore now has 17
exports and 120 flat imports including volume and filesystem helpers.
HIToolbox binds six CarbonCore calls and retains 137 flat imports.
AE and AppKit keep the same bindings. This host check does not exercise
resource forks or keyboard input.

Two AE names are shared by HIToolbox and AppKit. The AE export list
also covers the 12 names from the LaunchServices open path. Seven are
additional descriptor operations, bringing the union to 21 without adding
imports. This script checks export coverage only for LaunchServices.
The AppKit CarbonCore pair
already binds in the icon experiment. These counts are local to this
experiment. For combined checks, merge the CarbonCore object lists and
export lists into one library, retaining each object once. The .inputs
files record the arguments for each image. All four strict links fail
without additional providers, including file services for aliases and
XPC for transport. No guest image, message delivery or handler execution
is established by this check.

## QuickDraw region dependencies

Run the first command with `link/regions.py` in place of `link/hitoolbox.py`
and a fresh output directory. The original experiment runs under
`baseline/`. The pinned Darling QDRegions.c and QDRects.c sources
(GPL-3.0-or-later) supply ten region and two rectangle functions.
Their six handle operations bind to CarbonCore from MacRecordHeap.c
and MacMemory.cpp. Use the union of the CarbonCore export lists and
one copy of each object when combining with other providers.

The isolated HIToolbox retains 19 exports and changes only the twelve
region and rectangle bindings. HIToolbox, QD and CarbonCore still have
141, 11 and 24 flat imports respectively. All three strict links fail.
Keep these diagnostics on the host. This checks neither drawing nor
region behavior.

## Classic-screen menu diagnostic

After the queue LTO command above, run with a fresh output directory.

```sh
python3 -IB link/menu.py "$scratch/src" "$scratch/work" "$scratch/engines" \
  "$scratch/relink" "$thin" "$scratch/queue/queue" "$scratch/menu"
```

The script first builds the ordinary event diagnostic. It then edits a
scratch copy of the hash-pinned MenuTracking.m. The classic screen bitmap
path stays intact. Without a classic screen, menu window creation returns
NULL. The native OpenGL presentation and cleanup paths are omitted.
This variant cannot display native Carbon menu windows.

The 19 AppKit names and 13 signed queue names overlap by six. The new
HIToolbox exports their union of 26. Its removed imports are 30 GL/CGL
calls, eleven CoreGraphics window helpers and objc_msgSend. The isolated
image retains 122 flat imports. AppKit must relink byte for byte.
The signed queue executable is an input only. Its separate provider
and guest test stay unchanged. Keep both diagnostic images on the host.

### Foundation handler registration

Foundation looks up five AE functions through dlopen and dlsym. The 21
exports above omit AEInstallEventHandler and AERemoveEventHandler.
Rebuild the export list from the same pinned objects in fresh scratch.

```sh
python3 -IB link/ae_handlers.py "$scratch/src" "$scratch/ae" "$scratch/handlers"
```

The host diagnostic has 23 direct exports and keeps all 13 CarbonCore
bindings. The upstream receiver adds 12 flat imports for 96 total.
Use handlers/AE.inputs for a separate strict relink. Never stage the
dynamic-lookup image in the guest. Link ae_handlers.o against strict
AE and libSystem with the bound-image lookup interpreter. The direct
AEGetEventHandler import ensures AE is present before dlopen.

Expected guest exit 37 covers opening AE, resolving all five names,
installing a handler, recovering and invoking it with the original
refcon, removing it, checking absence and closing the handle. Codes
41 through 47 identify the failing step in order. The client does
not test interprocess event delivery or the Foundation wrapper.
