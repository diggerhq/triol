# AppKit menus (U06)

Original `NSMenu` / `NSMenuItem` for Tirol: main menu export to the shell's
global menu bar, key equivalents, `validateMenuItem:` auto-enabling,
contextual menus and a Services menu stub. Objective-C, no SDK headers.

```
frameworks/AppKit/menus/check.sh   # needs clang + GNU libobjc (apt: clang libobjc4)
```

| Path | What |
|---|---|
| `Menus.h`, `Menus.m` | The implementation and the MB0 boundary functions |
| `tests/Foundation/`, `tests/AppKit/`, `tests/root.m` | Stubs for N01/N03 Foundation and U01 AppKit core |
| `tests/bar.m` | Stub menu-bar server: reads a replay script, prints MB0 snapshots and the action trace |
| `tests/app.m` | "Tally", an original stand-in for the G8 app's menus |
| `tests/script.txt`, `tests/expected.txt` | Replay vector and expected trace |
| `tests/neg-*.txt`, `tests/services*.txt` | Negative controls and traps |

## Behaviour

- **Validation** (`autoenablesItems`, default on): an item with a submenu is
  enabled; otherwise the target is the item's target or, when nil, what
  `-[NSApplication targetForAction:to:from:]` finds; then `validateMenuItem:`,
  then `validateUserInterfaceItem:`, else enabled. No action or no target:
  disabled. With auto-enabling off, `setEnabled:` stands.
- **One firing path.** Key equivalents, menu-bar picks and contextual picks
  all go through `Fire()` in `Menus.m`, which re-validates and never sends the
  action of a disabled item (the `U06-GUARD` line).
- **Key equivalents**: `charactersIgnoringModifiers` compared case-insensitively;
  the item's mask (default Command) must equal the event's Shift, Control,
  Option, Command bits exactly; a single upper-case A-Z equivalent implies
  Shift. Hidden items, separators and the Services menu are skipped.
- **Traps** (`T0 UNSUPPORTED 0 <what>`, exit 77): `menu_services` (opening or
  using Services), `menu_item_view`, `menu_popup_positioning`,
  `menu_bar_visible`, `menu_shared_submenu`, `menu_item_reused`,
  `menu_index_range`, `menu_overflow`.

## MB0: menu-bar wire, proposed v0

X03 hosts a fixed menu bar; no interface yet lets an app publish its own
(`tests/X03_GAP.md`). U06 proposes this one for the coordinator. ASCII lines,
LF, single spaces; text fields are lower-case hex UTF-8, `-` when empty.

```
MB0 BEGIN main|context
MB0 MENU <path> <e|d> <title>              item with a submenu, children follow
MB0 ITEM <path> <e|d> <key> <mods> <title> mods: hex NSEventModifierFlag bits
MB0 SEP <path>
MB0 SVC <path> <e|d> <title>               Services submenu (contents not exported)
MB0 END
```

`<path>` is dotted 0-based item indexes from the menu root (`2.3` is the
fourth item of the third top-level menu); hidden items are omitted but keep
their index. The app republishes the whole main menu whenever it changes
after an event. The shell answers a pick with the path
(`U06MenuBarPerform`, 1 sent / 0 disabled or no target / -1 bad path) and a
contextual menu with a path or nothing (`U06BarPopUp`).

## Evidence

- **Host replay** (`check.sh`): 27 scripted inputs: 12 actions fire through
  key equivalents, the bar and a contextual menu; disabled items, modifier
  mismatches and hidden items do not; the trace matches `tests/expected.txt`.
- **Negative control**: `check.sh` deletes the `U06-GUARD` line and requires
  the app's own independent check to stop with `T0 PANIC disabled_item_fired`
  (exit 70) on the key, bar, hand-disabled and contextual routes.
- **Not done**: no guest run, no Mac reference capture and no G8 app, so the
  positive gate ("menus appear in the Tirol menu bar, key equivalents fire the
  same actions as on the Mac") is **BLOCKED**, not passed.

## Stubs

- Foundation (`tests/Foundation/`, `tests/root.m`): root object, strings.
- U01 AppKit core (`tests/AppKit/AppKit.h`, `tests/root.m`): `NSEvent`,
  `NSResponder`, `NSView` (`menuForEvent:`), `NSWindow` (`performClose:`),
  `NSApplication` (`setMainMenu:`, `setServicesMenu:`, a one-window
  `targetForAction:to:from:`, `sendEvent:` that tries the main menu for
  Command keys).
- X03 menu-bar server (`tests/bar.m`).
- G8 app (`tests/app.m`).

## Unknowns

- Whether a matched but disabled key equivalent is consumed on the Mac. Here
  it is not (the search continues and the event is unhandled).
- `performActionForItemAtIndex:` here refuses disabled items; the Mac may not.
- Hidden items never match (as with `allowsKeyEquivalentWhenHidden` off).
- Non-ASCII and function-key equivalents compare bytes only.
