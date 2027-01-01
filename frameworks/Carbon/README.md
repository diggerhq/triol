# U18 Carbon hot keys and input sources (`frameworks/Carbon`)

Original C implementation of the Carbon/HIToolbox calls that E04 ranks for the v2 corpus
(`research/v2-demand/ranked/X04.tsv`, Carbon rows): global hot keys, Carbon event handlers
and Text Input Sources. No Apple code, headers or artwork.

| Path | What |
|---|---|
| `include/Carbon/Carbon.h` | Declarations of the subset (types, four-char codes, OSStatus values, modifier bits). |
| `include/Carbon/tirol_cf.h` | The CoreFoundation surface Carbon consumes, plus one adapter for immortal objects. |
| `src/events.c` | Targets, `InstallEventHandler`/`RemoveEventHandler`/`Add`/`RemoveEventTypes…`, `GetEventClass`/`Kind`/`Parameter`, `Register`/`UnregisterEventHotKey`, `GetCurrentKeyModifiers`, secure input, `LMGetKbdType`. |
| `src/tis.c` | `TISCopyCurrent…InputSource` (four variants), `TISGetInputSourceProperty`, `TISSelectInputSource`, the `kTIS*` keys. |
| `src/ports.h` | The interface to the desktop input server (X04 injection, U01 focus) and the runtime trap. |
| `tests/` | Test-only stand-ins (CF, server), the test app, the scenario, the expected trace, the grader and `symbols.tsv`. |

## Behaviour

- A hot key is a system-wide chord (virtual key code + cmd/shift/option/control) claimed in
  the server. A chord claimed by any process returns `eventHotKeyExistsErr`. The server
  routes a matching keyDown to the owning process, whatever window has focus, and the key
  window never sees it. The keyUp of that key is the released event. Caps Lock, keypad,
  function and device-dependent bits do not take part in the match.
- The event goes to the target given at registration. Handlers run newest first until one
  returns something other than `eventNotHandledErr`. An unhandled event on the dispatcher
  target then goes to the application target.
- `GetEventParameter(kEventParamDirectObject, typeEventHotKeyID)` returns the registered ID.
- Input sources are the three X04 layouts: `com.apple.keylayout.US`, `…German`, `…ABC`
  (Japanese romaji). All of them are keyboard layouts, ASCII-capable and enabled. Only the
  current one is selected. Sources are immortal, and `CFRelease` on a copied source is
  balanced.
- Secure event input is a counter. Hot keys still arrive while it is on.

## Unsupported (traps)

Seven ranked symbols are defined but trap. They print `T0 UNSUPPORTED <launch> <symbol
lower-case>` and return `unimpErr`, or NULL. The app keeps running, and the runner fails the
run. These are `CopySymbolicHotKeys`, `Push`/`PopSymbolicHotKeyMode`,
`TISCopyInputSourceForLanguage`, `TISCreateInputSourceList` (needs CFArray/CFDictionary),
and the `kTISPropertyUnicodeKeyLayoutData` and `kTISPropertyIconRef` properties.
A symbol outside the ranked list is not defined, so the dynamic linker (C03/C05) reports it.

## Check

```sh
frameworks/Carbon/check.sh     # needs clang, nm, python3
```

1. Builds `src/` as arm64-apple-macos11 objects (`-ffreestanding`, no SDK).
2. `tests/symbols.py` checks that `tests/symbols.tsv` lists exactly E04's 44 Carbon symbols
   with the same app counts. `nm` checks that every listed symbol is defined.
3. Runs `tests/input.txt`, the scripted scenario in X04's NSEvent line grammar, and diffs the
   output against `tests/expected.txt`. `tests/grade.py` then grades the trace.
4. Each trap: the record appears with its name, the app survives, and the grader rejects the run.
5. Four mutants of `src/` must be rejected: Option/Command swapped, no dispatcher→app
   forwarding, Caps Lock in the chord, and a fixed input source.

## Limits

- Host only. `tests/expected.txt` is this implementation's synthetic oracle. It is not a Mac
  capture, and no guest run exists (see the report).
- The server, the CF objects and the trap emitter are stand-ins (`tests/`).
- Not modelled: `CallNextEventHandler`, `EventHandlerCallRef` (NULL is passed), hot key
  options, `kTISNotify…` delivery (the keys exist), and threads (ports.h is single-threaded).
