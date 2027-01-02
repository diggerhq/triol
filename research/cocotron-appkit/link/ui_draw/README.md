# Swift NSView redraw on the signed CPU display

An opt-in ARM64 guest experiment. A Swift NSView draws a lake scene with
AppKit colors and rectangle fills. The Objective-C window driver orders
a borderless window, displays it, changes the Swift property and requests
display through needsDisplay. NSWindow.displayIfNeeded dispatches the
second callback. The driver never calls draw directly.

## Reproduce

Use the existing #681 strict L04 keyboard build, #684 installed Swift
runtime and matching pinned Darling sources. Use Swift 6.4.2, LLVM 21.1.8,
the C05 Rust toolchain and qemu-system-aarch64 with ramfb. Run from
research/cocotron-appkit. The two Git objects below are inputs only.
No merge or modification to a source checkout is needed.

```sh
git fetch origin refs/pull/674/head refs/pull/723/head
scratch=$(mktemp -d)
k="$scratch/trees"
bash link/ui_draw/kernels.sh "$k"
python3 -IB link/ui_draw/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$LAYOUT" "$LINK" "$k/repeat" "$k/stock/runtime/start/target/debug/tstart" \
  "$k/stock-kernel/kernel.elf" "$k/repeat-kernel/kernel.elf" "$scratch/out"
```

- CACHE contains tc/usr and hostlibs. RUNTIME contains #684 install and
  res. SRC contains darling, darling-cocotron and the #681 pinned sources.
  SDK is the populated L04 guest sysroot.
- LAYOUT is a JSON array of the #681 signed tstart arguments with absolute
  file paths. Only --interp and --image paths are read. images.json pins
  the interpreter and closed provider set, including stock AppKit and
  Swift Core, and records the two slide layouts. The key client is omitted.
- LINK is the trusted local #681 strict CPU ld64.lld command, shell-quoted
  with absolute input paths and without -o. Include constructor.o and the
  selected NSDisplay object. Exactly one tirol_display.o and one xrgb.o
  are replaced. The stock relink must reproduce the pinned bytes.
- kernels.sh exports #723 a86bc525 twice. The second scratch tree receives
  only the #674 5dc96bd4 compositor, harness and sender changes, adding
  its repeat-display feature alongside the later input and worker options.
  The original build and key_input.py invocation remain single-submit.
  Only --two-submits enables TIROL_TWO_SUBMITS in the serial backend.
  Pair it with the C05_REPEAT sender and kernel.
- Each boot writes about 128 MiB. Allow 2 GiB plus builds. Default
  parallelism is two boots. Increase with --jobs on a larger machine.

## Checks

All 12 signed runs must exit 37 with two Swift callbacks and an intervening
invalidation. Each row runs on both layouts in both color orders.

| Mode | Compositor submissions | Final QMP pixels |
| --- | --- | --- |
| repeat | Same surface, first then changed hash | Second scene |
| stale | Extra explicit flush consumes both slots before invalidation | First scene |
| stock | Original one-frame transport | First scene |

The explicit flush is a negative control. AppKit already flushes during
display. Counting callbacks alone misses a stale compositor frame.
The reference model computes each 800×600 image independently in Python.
FNV-1a on BGRA yields c6def2b7824fd20d for gold and 346e7d008cb552cd
for cyan. Compare the per-commit hashes with the compositor log and
every final RGB byte with the QMP screendump. The two scenes differ at
11,760 pixels. See proof.json and each case's ramfb.log and screen.ppm.

The stock AppKit SHA-256 starts ed84424b, the opt-in build cafc5433.
Both have 5,379 exports and the same chained imports. This is a bounded
two-submit experiment for one window. It does not run SwiftUI or Ghostty.

Original Apache-2.0 experiment. The scanout helper adapts this repository's
runtime/start/tools/display.py. No SDK, provider or executable is included.
