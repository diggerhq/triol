# CoreUI drawing option values

Opt-in extension to the pinned CoreUI catalog provider. This checks
the option dictionary contract only. No widget renderer is supplied.

Use LLVM 21.1.8 and [stock signed replay inputs](../ui_draw/README.md).
DARLING is the configured [2e20fd3d checkout](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/private-frameworks/CoreUI)
(GPL-3.0-or-later). SDK is the strict L04 library sysroot. UNITS contains
the ten [catalog objects](../catalog.py) without forwarding fallbacks.
From research/cocotron-appkit with a fresh OUT path run

```sh
python3 -IB link/cui_web/check.py "$RUNTIME" "$LAYOUT" "$SDK" "$UNITS" \
  "$OUT" "$DARLING" "$TSTART" "$KERNEL"
```

The stock provider must reproduce SHA-256 prefix 0e55a118 byte for byte.
Compile CUIDrawOptions.m locally after verifying the source and header
pins. Use only the original 45 exports and the 33 additional constants.
The independent client must fail its original link on exactly the new
names. It checks every string by value, including the indeterminate
progress bar whose value differs from its symbol name. A freshly created
equal key replaces an existing dictionary entry without growing the
dictionary. The widget value remains unchanged and the absent size key
stays absent.

Measured on #777 combined tree a9ad6365 with the stock lookup, provider
a0fbfdd5 and client b95dbfb0. Both signed layouts passed at 5,287 pages
and exit 37. Existing import bindings stayed unchanged.

## Host-only strict link

Use the expanded WebCore clang++ link array from the #780 comparison,
including the #778 marker slice, #779 direct UT and LaunchServices
providers and #780 ImageIO. Keep the -framework CoreUI pair in LINK.
Leave the undefined policy to the checker. From the build directory run

```sh
python3 -I "$ROOT/research/cocotron-appkit/link/cui_web/delta.py" "$OUT" "${LINK[@]}"
```

Both links must fail on unresolved names. Only the 33 expected names
may disappear. Measured 87 before, 54 after. Neither incomplete link
enters the guest.
