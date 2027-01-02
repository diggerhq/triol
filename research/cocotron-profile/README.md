# N01-2-1: non-Darling profile header for Cocotron AppKit

`include/tirol_cocotron_profile.h` is an original header that supplies the
declarations Darling's Cocotron AppKit keeps behind `#ifdef DARLING` and that
N01-2's build (`arm64-apple-macosx11`, no `DARLING`) needs. N01-2 consumes it
as one more `-include` next to its shim; nothing in `research/cocotron-appkit`
is edited.

| Supplied | Kind | Needed by |
|---|---|---|
| `NIBDEBUG(...)` | no-op variadic macro | `nib.subproj/NSNib.m`, `nib.subproj/NSNibLoading.m` |
| `NSWindowWillOrderOnScreenNotification` | `extern NSString *const` | `NSAccessibilityServer.m` |
| `NSWindowWillOrderOffScreenNotification` | `extern NSString *const` | `NSAccessibilityServer.m` |

Each one's source facts (upstream header and line, where it is defined, how the
user calls it) are in `declarations.json` and repeated in `results/report.json`.
`NSWindowDid{On,Off}ScreenNotification` sit in the same `DARLING` block but no
other file needs them, so they are left out. The header does nothing when
`DARLING` is defined, and the constants only apply to Objective-C.

## Result

clang 21.1.8, N01-2 at `a055d0f` (its pins, profile, `fetch.sh`, `measure.py`
and shim unchanged), darling-cocotron `28b9a60`.

- Baseline (N01-2's shim only): all three files fail, as N01-2 reported.
- Positive (shim + this header): all three compile to thin arm64 objects.
- Negative: removing any one declaration makes each of its users fail with
  `use of undeclared identifier '<name>'` or
  `call to undeclared function 'NIBDEBUG'`; the checker requires that error.
- Full AppKit rebuild: 412 → 415 / 437 compiled, no file that compiled before
  fails, new classes `NSNib`, `_NSAccessibilityNotifier`, `_NSAccessibilityToken`.

## Check

```sh
./check.sh          # offline: 12 unit tests + verify + clang -fsyntax-only probe per declaration
CC=clang NM=llvm-nm ./check.sh --full   # fetch N01-2 + its inputs, rebuild, report byte-equal
```

The probe (`tools/check.py probe`, needs only `clang`) compiles each
declaration's `probe` line from `declarations.json` against the header and
again with that declaration's line removed: it must pass, then fail naming it.
A renamed macro or a wrong type (`-Werror=incompatible-pointer-types`) fails
the default check.

`--full` takes N01-2 from this repository at the pinned commit (`git archive`),
runs its `tools/fetch.sh` (network), then `tools/check.py full`. Build products
go to a `mktemp -d` directory. `N01_2_SRC=<dir>` reuses a fetched tree,
`N01_2_DIR=<dir>` an extracted `research/cocotron-appkit`.

## For N01-2

Add `-include research/cocotron-profile/include/tirol_cocotron_profile.h` after
the shim (as `tools/check.py full` does by appending it to the shim).

## Stubs

- **N01-2** (PR #310) not merged: used read-only at `worker/N01-2` `a055d0f`.
- **R01** via N01-2: public objc4-951.7 headers stand in. Nothing is linked or run.
- **Ticket** defined in #307, not yet on main.
