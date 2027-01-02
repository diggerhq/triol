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
