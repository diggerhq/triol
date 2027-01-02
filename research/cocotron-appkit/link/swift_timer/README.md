# Ghostty About window timer

Append to the #857 Foundation build with #864 Date and the same Combine
module, helper headers and signed framework used by #867. With those inputs
already present, the only extra arguments are

```sh
--source "$LINK/swift_timer/Timers.swift" --include "$LINK/swift_timer/interop"
```

Keep the interop directory on downstream import paths. With a separate
build, include #864 Date.swift and its interop directory and pass
`--include "$MOD" --include "$MOD/COpenCombineHelpers/include" --library "$COMBINE"`
once. Use the matching native Combine module and enable blocks.
Check direct exports after linking with

```sh
python3 -IB "$LINK/swift_timer/check.py" --thin "$THIN" --image "$OUT/Foundation"
```

## Evidence

Ghostty 1.4.0 arm64 slots 603–606 and 609–610 are strong Foundation
imports. At 0x10001d1b0 AboutViewModel passes 3 seconds in d0, absent
tolerance in x0/w1, the run loop and mode in x2/x3, and indirect absent
options in x4. The result in x0 goes to Combine autoconnect and sink.
The caller uses the main loop in common modes. No RunLoop Scheduler
conformance is imported here. Dispatch scheduler imports use ordinal 30.

The publisher creates one repeating timer per connection and invalidates
it on cancellation. U13 PassthroughSubject handles individual downstream
demand. Darling Foundation 4bca94dd src/NSTimer.m and src/NSRunLoop.m
supply the block factory and mode registration. CoreFoundation d11dc471
NSTimer.m supplies the concrete block timer, tolerance and invalidation.
Date uses #864's CF clock. The overlay does not implement a scheduler.

## Local verification

With Swift 6.4.2, clang++, libstdc++, LLVM 21, the pinned Ghostty slice
and U13 Sources tree from PR 177 in git, run

```sh
python3 -IB "$LINK/swift_timer/check.py" --thin "$THIN" \
    --base "$LINK/swift_foundation" --date "$LINK/swift_date"
```

Point base at #867 (d526fca7) and date at #864 (aa98baf2).
The host client runs real Linux Foundation timers and U13 Combine, including
a negative control disabling invalidation. The Darwin diagnostic uses the
#867 scratch NSObject header and builds with and without Timers.swift.
It checks the separate client's imports, matrix, calling convention,
selectors, preserved baseline exports and Combine names against the host
library. These checks do not execute Darling, establish SDK linkage or
prove guest icon cycling. Never stage diagnostic outputs.

Original Apache-2.0 code using public Swift API shapes, the pinned Darling
declarations and Ghostty 83fb9562 AboutViewModel usage. No vendored sources.
