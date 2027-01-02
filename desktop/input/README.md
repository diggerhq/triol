# X04 input and keyboard layouts (`desktop/input`)

`tirol-input` is a `no_std` crate that turns virtio-input events into the NSEvent stream a
macOS app sees: key codes, modifier flags, characters, mouse, tablet and trackpad gestures.

```
virtio-input (virtio-mmio, id 18) -> evdev events -> key table (evdev, HID, kVK) -> layout -> NSEvent
```

- `src/virtio_input.rs`: device bring-up (VERSION_1 only) and event queue polling, on F09's
  `tirol-virtio` MMIO transport. It detects the device kind from its capability bits.
- `src/keys.rs`, `tools/keytable.py`: one row per physical key (evdev code, HID usage, macOS
  `kVK_*`, xkb name, QEMU qcode, class). It is original data, and `src/keys_gen.rs` is generated from it.
- `src/layout.rs`, `src/layouts_gen.rs`: U.S. (ANSI), German (ISO) and Japanese (JIS) compiled by
  `tools/xkbgen.py` from the pinned xkeyboard-config 2.49 symbols
  (`third_party/xkeyboard-config`, MIT, PROVENANCE.json and NOTICE from the I01 pipeline,
  re-import with `tools/import_xkc.sh`).
- `src/keyboard.rs`: modifiers, Caps Lock, Control characters, dead keys (`src/compose.rs`), and
  function, keypad and media keys.
- `src/ime.rs`: the input-method hook (`InputMethod` trait, `Direct` default, commit and mark
  actions).
- `src/pointer.rs`, `src/touch.rs`: mouse and tablet, plus the trackpad recognizer (one-finger
  tracking, two-finger scroll and pinch).
- `src/nsevent.rs`, `src/encode.rs`: NSEvent records and their line format, one DATA payload each.

## Check

```
RUSTUP_TOOLCHAIN=1.90.0 desktop/input/check.sh
```

The script runs fmt, clippy, the 17 unit tests, a no_std build, the I01 import check, a
generated-table freshness check and the expected streams. It then replays each vector
(`vectors/*.txt`) into the QEMU guest (`guest/`) over QMP with `tools/drive.py`, and the T0
runner grades every record against `vectors/expect/*.json`. The expected streams come from
`tools/model.py`, an independent Python statement of the rules below that shares only the data.

Negative controls, each rejected for its own reason:

- `swap-option-command` (Option and Command swapped): fails 2 unit tests, and fails the US and
  German guest runs with `wrong_challenge` at the first Command flagsChanged.
- `vectors/negative/unmapped-key.txt` (Henkan has no Mac key): the guest traps it as
  `T0 UNSUPPORTED 1 ev_1_92` and the run fails with `unsupported`.

## Rules (what the model and the translator both state)

- keyCode: `kVK_*` of the physical key. On ISO layouts the key left of 1 is `kVK_ISO_Section`
  (0x0A) and the key right of left Shift is `kVK_ANSI_Grave` (0x32).
- modifierFlags: device-independent bits (Shift 0x20000, Control 0x40000, Option 0x80000,
  Command 0x100000, Caps Lock 0x10000), device-dependent left/right bits, and 0x100 on every
  event. Arrows add NumericPad and Function. Other function keys add Function. Keypad keys add
  NumericPad. Modifier keys post flagsChanged (type 12) only. Key repeats (value 2) are dropped.
- characters: level = Shift + 2×Option of the layout's four levels. A key with ≤2 levels
  ignores Option, and a key with 1 level ignores both. charactersIgnoringModifiers is the
  Shift-only level. Caps Lock upper-cases single-scalar lower-case letters. Control maps
  @–_ and a–z to C0. A dead key gives empty characters, then the Unicode canonical composition
  with the next ASCII letter. If no composition exists it gives accent+letter. Dead key + space
  gives the accent, and two dead keys give both accents. Command and Control bypass dead keys.
- media keys (mute, volume): NSSystemDefined subtype 8, `data1 = NX_KEYTYPE << 16 |
  (0xA down / 0xB up) << 8`.
- pointer: 1280×800 points, reported in 1/100 point, with a Cocoa (bottom-left) origin. Moves
  and drags carry deltas, and clicks have clickCount 1. The wheel scrolls 1 line per notch in
  the natural direction, not precise.
- trackpad: one finger moves the pointer. Two fingers lock to scroll or magnify after 8 points
  of movement. Scroll is precise with phases began/changed/ended, and magnification is a
  relative distance change in 1/10000. A third finger ends the gesture.

## Divergences and gaps (known, not hidden)

- **Not graded against a Mac yet.** The expected streams are this model's claim about macOS, not
  a capture. `vectors/mac-reference/` says what is needed. Until then the brief's positive gate
  is **pending**.
- The pinned xkb U.S. map (`macintosh_vndr/us(extended)`) has no Option layer, so Option+letter
  gives the plain letter where a Mac gives ß, å, a dead acute and so on. German has its Option
  layer from `macintosh_vndr/de`. The U.S. vector asserts only Option's flags.
- The Japanese layout is the Romaji (ABC) source. Eisu and Kana reach the IME hook as keys with
  empty characters, and no kana input method ships. The hook is covered by a host test with a
  mock IM.
- Unverified against a Mac: characters on keyUp after a dead key, Cmd+Shift characters, the
  Clear key's Function flag, media event flags.
- Not implemented: autorepeat, click-count timing (double click), pointer acceleration, scroll
  momentum, rotation, tap-to-click, smart zoom, force touch, horizontal wheel (QEMU's virtio mouse
  sends nothing for wheel-left/right), key equivalents and menus (the app side).
- QEMU emits `BTN_GEAR_UP`/`DOWN` on each wheel-notch release, and the translator ignores them
  because `REL_WHEEL` has already scrolled.

## Stubs

- Screen geometry: a fixed 1280×800-point screen with one key window, until X01
  (`desktop/compositor`, PR #68) provides displays, windows and focus. Events are not routed to
  windows.
- Pointer position starts at the screen centre, because there is no compositor cursor.
