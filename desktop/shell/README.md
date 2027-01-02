# X03: Tirol shell

An original desktop shell for Tirol: a global menu bar, a launcher rail, an
app switcher, a file panel and a notifications area. It is `no_std` Rust
(`alloc` only) and draws into V01's `Canvas` with V01's 5x7 font.

```
desktop/shell/check.sh          # fmt, clippy, tests, builds, host-sim grading
desktop/shell/check.sh --qemu   # also boots the guest under QEMU and grades it
```

Build products go to `build/x03-*` at the repo root (ignored by Git).

## Layout

| Path | What |
| --- | --- |
| `src/shell.rs` | Shell state machine: launch, focus, switcher, menus, files, notifications, quit |
| `src/draw.rs` | Full-frame renderer (800x600 XRGB8888) |
| `src/host.rs` | `WindowHost`: what the shell needs from the compositor |
| `src/input.rs` | Replay input wire v0 (`X3IN`, 8-byte records) |
| `src/records.rs` | T0 v0 records (`DATA` hex payloads, `UNSUPPORTED` names) |
| `src/layout.rs`, `vectors/layout.json` | Geometry and palette (kept in step by a test) |
| `tests/x01_stub/` | Stand-in for X01 window management, the `x03-sim` host simulator and the shell tests |
| `guest/` | Guest harness: A01 boot path, V01 ramfb, the replay at A01's input page |
| `check.py`, `test_check.py` | Independent grader and its mutation self-test |
| `vectors/replay*.json`, `expect/profile*.json` | Replay scripts and reference profiles |
| `evidence/` | Records, QMP screendumps, results and logs of the last `check.sh --qemu` |

## Design

- **Menu bar** (top, 28 px): a peak mark, the focused app's name chip (opens
  its app menu: ABOUT, QUIT), then FILE and EDIT menus from the focused app,
  and a bell with an unread badge at the right.
- **Launcher rail** (left, 64 px): square letter tiles in each app's accent,
  an amber bar left of a running app and a ring on the focused app. Clicking a
  running app focuses it instead of launching a second copy.
- **Switcher**: hold Super and press Tab. It lists running apps in
  most-recently-used order, starting on the second entry, and commits when
  Super is released. Esc cancels.
- **File panel**: the FILES tile opens a panel over the host's directory
  listing (`WindowHost::read_dir`), starting at `/USERS/TIROL`.
- **Notifications**: app notifications appear as a toast and count on the
  bell. The bell toggles a notification centre and marks everything read.
- **Keys**: Super+Q quits the focused app and Super+N sends it `New`.
- **Palette**: slate wallpaper with flat peaks, a dark bar and rail, accent
  title bars for the focused window. No Apple artwork, glyphs or layout
  borrowed; no third-party assets.

The shell shows an app as running only until the host reports its exit
(`HostEvent::Exited`). The `stale-running` feature drops those events; it is
the negative control.

## Evidence protocol

The runner loads an input page at `0x41000000`: 16 random challenge bytes,
then a v0 script. The guest prints `T0 BOOT 14` and then only T0 v0 records:

- `T0 START 1` and `T0 DATA 1 1 <challenge>` for the shell. Each app launch
  is `T0 START n` followed by the app's own `T0 DATA n 1 hex("app=NAME\n")`,
  and each quit is `T0 EXIT n 0`.
- At each checkpoint the shell renders, then sends
  `T0 DATA 1 1 hex("X03 CK id focus=.. running=.. ..")`, then waits for one
  byte on the PL011 receiver. The runner takes a QMP screendump before it
  sends that byte.
- At the end: `T0 EXIT 1 0`, `T0 CLEAN <live apps> <live windows>` and
  `T0 END`. Here CLEAN counts the apps and windows left alive when the shell
  exits, so a clean run reports `0 0`.

`check.py` takes the running set from START and EXIT records, not from the
shell. It checks that set against the shell's state line and against the
pixels (rail bars, focused title bar, chip, switcher ring, dropdown, file
panel, badge, centre) at every checkpoint, then checks the record skeleton
against `expect/profile.json`, the challenge echo, CLEAN and END.

- **Positive** (`vectors/replay.json`, 13 checkpoints): launch NOTES, SKETCH
  and TALLY; switch with the switcher, a rail click and a window click; use
  the file panel and the notification centre; quit all three (app menu QUIT,
  then Super+Q twice).
- **Negative control** (`--features stale-running`): caught at ck 11 by both
  the state line and the rail pixels. `test_check.py` also paints a stale bar
  into a frame and expects the pixel check to catch it.
- **Unsupported**: SETTINGS traps `T0 UNSUPPORTED 1 shell_settings`, as do
  the ABOUT and UNDO menu items (`menu_about`, `menu_undo`).
- **Replay**: old records graded against a new challenge fail.
- **Guest and host sim** frames must be identical at every checkpoint.

## Stubs

- **X01 compositor** (PR #68, not on main) is stubbed by `tests/x01_stub`.
  X01's `Compositor`/`Server` has no window-management hooks: no toplevel list
  with app ids, no activate/raise, no close request and no client-exit event.
  The stub implements `WindowHost` with in-process apps (NOTES, SKETCH, TALLY,
  FILES), a cascade placement and a fixed directory tree. A real run needs an
  X01 adapter behind `WindowHost` (see `src/host.rs` for the Wayland
  mapping).
- **Apps** are in-process stand-ins, not Wayland clients or separate
  processes. Their `START`/`EXIT` records come from the stub.
- **Input** is the replay page, not a virtio-input device.
- **Files** come from the stub's tree, not a file system.

### Launcher policy

X3IN version 1 adds auto-hide (kind 6, code 0 or 1) and motion (kind 7,
physical x/y). Version 0 retains its event set. The shell starts pinned.
Auto-hide expands the work area from (64,28,736,572) to (0,28,800,572).
Motion at the left edge below the menu reveals an overlay until the pointer
leaves the rail. Only persistent changes reflow the stand-in host's cascade.
Hidden tiles pass clicks through to windows. The compositor can paint the
same chrome over its own 800×600 frame with draw::overlay.

Run desktop/shell/check.sh --qemu for host and ramfb checks. The X03
harness still uses the test X01 adapter. This checks the shell side only.
