# qa/reference-gui — GUI reference captures on a Mac (E02)

Extends the A09 harness (`qa/reference`) to GUI apps. On the authorized reference Mac (Limrun macOS VM, as in C01) `gui.py` launches a target app, replays a `tirol-input` v0 script (E03, `qa/visual`) and records per run:

- a screenshot and accessibility tree at every named checkpoint (`captures/<name>.png`, `.ax.json`, E03 formats)
- the replay transcript (`transcript.json`)
- stdout/stderr, exit status and the files the app wrote (`record.json`, kind `tirol-gui-capture` v0)
- the host, with `native_status` decided by the A09 rule (native only on untranslated Darwin arm64)

Two runs are graded with the E03 comparator plus a byte comparison of streams and file effects (`gui.py compare`).

## How it works

- `probe/` — **GuiProbe.app**, our background agent app (LSUIElement). The harness starts it with `open -g` so it runs in the GUI session and the TCC grants (Accessibility, post events, Screen Recording) attach to it. It speaks JSON lines over a Unix socket: launch the target, list windows, read the AX tree, post pointer/key/text/scroll events, capture a window (ScreenCaptureKit on macOS 14+, CGWindowList before), quit.
- `standin/` — **TirolStandin.app**, a 320×200 window with a text field, checkbox, progress bar, status label and OK button, built from our own source. It prints `ready`/`ok …`/`bye` and writes `result.txt` into `$TIROL_GUI_OUT` when Save is checked.
- The app is launched with no arguments: AppKit NSLogs `-Key Value` argument defaults to stderr with a timestamp and pid. stdout and stderr are compared byte for byte, with no normalization.
- Screenshots are the window's content area (title bar cropped) at 1 pixel per point; the capture repeats until two consecutive frames are identical. AX trees drop title-bar chrome and use viewport-point frames.
- Before replay the harness makes the target the active app: a probe activation request, then (macOS 14+ may ignore requests from a background app) a click in the middle of the title bar. The record says which worked (`capture.activation`).
- Text goes in as key events carrying the text (`--text-mode unicode`, layout independent) or as ANSI key codes with shift for capitals (`--text-mode keys`, letters, digits, space). `mac.sh` tries unicode first and falls back to keys; the record says which (`capture.text_mode`).
- A run that fails leaves `diagnosis.json`: the frontmost app, whether the target is active, its focused element, and its full AX tree.
- `--skip-click k` is the negative control: it drops the k-th click and the wait right after it.

## Commands

```sh
python3 qa/reference-gui/gui.py host
python3 qa/reference-gui/gui.py build --out OUT/build                     # macOS only: clang + ad hoc codesign
python3 qa/reference-gui/gui.py capture SCRIPT --app APP --probe-app PROBE.app --out RUN [--skip-click K]
python3 qa/reference-gui/gui.py compare RUN_A RUN_B [--regions R] [--out res.json]   # exit 0 pass, 1 fail
python3 qa/reference-gui/gui.py publish RUN --out DIR                      # Git-safe part + private.json
python3 qa/reference-gui/gui.py validate RUN/record.json
qa/reference-gui/check.sh                                                  # Linux self-test (fake probe)
```

## On the reference Mac

```sh
qa/reference-gui/mac.sh build OUT
lim macos grant OUT/build/GuiProbe.app accessibility post-events screen-recording    # from outside the VM
qa/reference-gui/mac.sh capture OUT
```

Expected: run1 vs run2 PASS; run1 vs skip2 (Save click skipped) FAIL with first divergent checkpoint `filled`.

## Evidence policy (A11)

Screenshots show AppKit-drawn controls, so PNGs never enter Git. `publish` refuses image files; it writes records, AX trees, transcripts and hashes, plus `private.json` listing each PNG for the private Modal Volume `tirol-reference` at `E02/<sha256>`. The coordinator uploads them. Mac-built binaries stay out of Git too.

## Stubs

- **G8 reference app** is not built yet. `standin/` (TirolStandin.app, our own source) stands in for it; replace the `--app` and script once G8 exists.
- Linux runs use `fake_probe.py` (test configuration only, a model of the stand-in); they are `native_status: pending` and are not evidence.
- No Mac capture yet: `evidence/` is added after the first run on the Limrun VM.
