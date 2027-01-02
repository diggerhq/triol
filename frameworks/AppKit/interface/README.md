# U01-3 · AppKit core interface declarations

Declarations-only public headers for NSResponder, NSEvent, NSView, NSWindow
and NSApplication, answering U03's interface request (#291). U01
(`frameworks/AppKit/core`) adopts them as its public interface; U03, U07 and
U10 drop their private stubs of U01.

```sh
frameworks/AppKit/interface/check.sh      # Debian: clang python3 git
```

Compile-only. Set `APPLE_CC` to an unwrapped clang if your `clang` is a
wrapper that injects host linker flags (Nix). No guest run, no Mac reference.

## Layout

| Path | What |
|---|---|
| `include/AppKit/*.h` | the headers; `#import <AppKit/AppKit.h>` with `-I include` |
| `tests/required.m` | every selector the ticket lists, overridden in subclasses with Apple's signature and calling `super` |
| `tests/gen_enums.py`, `vectors/enums.json` | enum and option values, each citing an open-source `file:line` (`refs`, `sources`), checked by `_Static_assert` and a run |
| `tests/selectors.py`, `vectors/demand.tsv` | each declared selector with its E04 corpus app count (none is zero) |
| `tests/Foundation/` | test-only Foundation stand-in for compiling the headers alone |
| `matrix/<U>/adopt.sh`, `matrix/<U>/shim/` | the edits each sibling makes to adopt the headers |
| `matrix/libc/` | test-only libc prototypes for the arm64-apple column (no SDK or libc for that target) |
| `matrix/U01/gaps.txt` | selectors declared here that U01 265783f does not yet implement |

## Compile matrix

`check.sh` fetches each sibling at its pinned commit (`git archive` into a
scratch directory), checks the unmodified sources against their own stubs
(baseline), applies `matrix/<U>/adopt.sh`, then runs `-fsyntax-only -Wall
-Wextra -Werror` against these headers, with each sibling's own test
Foundation. Columns: host (Linux, GCC libobjc ABI) for all listed sources;
`arm64-apple-macos11 -ffreestanding -nostdlibinc` for the headers and the
framework sources (Core.m, Controls.m, Layout.m, Appearance.m), with the few
libc calls they make declared by `matrix/libc/`.

| Row | Commit | Adoption edits |
|---|---|---|
| U01 core | 265783f | `Core.h` keeps only U01-private names; ivars move to `AppKit/TirolIvars.h`; `type`, `styleMask`, `initWithContentRect:styleMask:backing:defer:` retyped to `NSEventType`/`NSWindowStyleMask`/`NSBackingStoreType`. 66 declared selectors unimplemented (`gaps.txt`), so this row uses `-Wno-incomplete-implementation`. |
| U03 controls | 6317855 | stub `tests/Core.h` replaced; its own NSEventType/NSEventMask enums deleted from `Controls.h`; `u03SubviewCount`/`u03SubviewAt:` → `subviews`; `[next mouseDown:]` (private ivar) → `[[self nextResponder] mouseDown:]`. |
| U07 layout | c1519f9 | stub `tests/AppKit/NSView.h` replaced by a shim that `#include_next`s the real one; `tl_subviewCount`/`tl_subviewAtIndex:` → `subviews`. `tl_name` and friends stay as U07 test helpers. |
| U10 appearance | be094f3 | U10 calls no U01 selector. `TestView` becomes an `NSView` subclass, and every U10 source compiles with `<AppKit/AppKit.h>` force-included (no name clash). |

Negative controls (each must fail, for the named reason): `NSEventTypeKeyDown
= 11` against the enum vector; `setNeedsDisplay:` retyped to `NSRect` and
`mouseDragged:` removed against `required.m`; `subviews` removed against U03
and U07; U03 with only its stub swapped (own event enums kept) clashes with
`<AppKit/NSEvent.h>`, proving the matrix uses these headers. A per-row
report with `convertPoint:fromView:` removed must read `U01 ok`, `U03 FAIL`
(error names `convertPoint`), `U07 ok`, `U10 ok`; `required.m` is not in that
run, so the failure is attributed to the row that needs the selector.

## Enum sources

Every value in `vectors/enums.json` cites at least one `ref:file:line` in a
pinned open-source tree (`refs`): GNUstep libs-gui (LGPL-2.1+), Cocotron
(MIT), ebiten (Apache-2.0). Only numbers are taken; no text is copied.
`gen_enums.py` refuses a value or size without a source. Two values
disagree between references (`divergent`): `NSFloatingWindowLevel` is 3 per
ebiten, GNUstep uses 2 and notes its levels do not match Cocoa;
`NSEventMaskAny` is all 64 bits per ebiten, GNUstep and Cocotron use 32.

## Design choices

- Methods, not `@property`: same selectors and dot syntax, and no
  auto-synthesis on the fragile GCC runtime the host tests use.
- No lightweight generics or nullability: `subviews`, `windows` return plain
  `NSArray *` so the headers also work with non-generic stub Foundations.
  ABI and selectors are unchanged.
- Instance-variable hook. The classes declare no ivars. On the arm64 Mach-O
  target (non-fragile ABI) the implementation keeps them private. The GCC
  libobjc host build is fragile: subclasses in other translation units must
  see the layout, so the implementation may supply `<AppKit/TirolIvars.h>`
  defining `TIROL_IVARS_<Class>`. It must be the same file for everything
  linked together (U03 subclasses NSView, so U03's host build needs U01's).
- `NS_ENUM`/`NS_OPTIONS` and `NSRunLoopMode`/`NSTimeInterval` are defined
  here only if Foundation does not; `NSString`, `NSArray`, `NSDate` are
  forward-declared.
- Window levels: only `NSNormalWindowLevel` (0) and `NSFloatingWindowLevel`
  (3); the rest derive from CoreGraphics levels and wait for that ticket.

## Limits

Compile-only: nothing here proves behaviour. Enum values are cross-checked
against open-source references, signatures are public-documentation facts;
neither is verified by a Mac capture (C01).
Foundation is each sibling's stub; the U03/U07 rows declare a two-method
`NSArray` in their shim because their stubs have none (a Foundation gap, not
AppKit). U03's tracking loop still uses its `U03NextEvent()` port;
`tests/required.m` shows the public `nextEventMatchingMask:untilDate:inMode:dequeue:`
call it would make once U01 implements it. NSScreen, NSCursor and
NSGraphicsContext stay in U01 (other interface tickets).
