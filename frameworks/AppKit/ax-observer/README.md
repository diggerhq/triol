# frameworks/AppKit/ax-observer — AX setting and observers (U11-2)

`AXUIElementSetAttributeValue`, `AXUIElementIsAttributeSettable` and `AXObserver` create/add/remove with notification routing, over an in-process element-tree interface that U11 binds to its real cells. Standalone C99, original, Apache-2.0.

| File | What it is |
|---|---|
| `axobserver.h/.c` | The library. Public `kAXError*` codes and notification names; `TirolAXTreeOps` is the tree interface (copy, is-settable, set, role per node; node 0 is the application). |
| `tests/observer_test.c` | **Test configuration only**: a stub tree (app, window, text field, static text, button) and 19 named checks. |
| `tests/vectors.json` | The named checks and the four mutants, each with the check it must fail first. |
| `check.sh` | Builds and runs the checks (ASan+UBSan when available), then each mutant. |

## Check

```sh
frameworks/AppKit/ax-observer/check.sh            # needs a C99 compiler and python3; CC=clang works
```

Under a second, no network, no QEMU, no Objective-C runtime. Last run: `evidence/check.log` (debian:trixie-slim, clang 19.1.7).

## Behaviour

- **Set:** element resolved to its pid's tree (none → `kAXErrorInvalidUIElement`); `is_settable` no → `kAXErrorAttributeUnsupported`, attribute missing → the tree's `kAXErrorAttributeUnsupported`; value kind must match the current value's, else `kAXErrorIllegalArgument`. Only then is `set_value` called.
- **Notifications from a set** (posted by this layer; the tree must not also post them): `AXValue` → `AXValueChanged`; `AXFocused` = true → `AXFocusedUIElementChanged`; `AXPosition` on an `AXWindow` → `AXWindowMoved`. App-initiated changes (focus by click, window created or moved by the app) are posted with `TirolAXPostNotification`.
- **Routing:** a registration on element E receives notifications posted for E; a registration on the application element receives them for every element of that pid. Matching happens at post time, one queued entry per matching registration, so each registration gets each notification once.
- **Run-loop-free delivery:** nothing is delivered until `TirolAXObserverDrain(observer or NULL)`, which delivers in post order, including notifications posted by callbacks. A registration removed (or observer released) before its entry's turn is skipped. There is no `AXObserverGetRunLoopSource`; U11 calls the drain from its server loop.
- **Limits:** 16 trees, 64 observers, 64 registrations and 256 pending entries per observer, 4096 callbacks per drain. A full queue drops that entry, counts it and returns `kAXErrorCannotComplete`. Single-threaded.

## Tirol choices, not checked on a Mac

- A set posts its notification even when the new value equals the old one.
- Only the four notifications above are accepted; any other name gives `kAXErrorNotificationUnsupported` (macOS accepts arbitrary names).
- Values are `TirolAXValue` boxes (string, number, boolean, point), standing in for CFString/CFNumber/CFBoolean/AXValue; U11's binding maps them.
