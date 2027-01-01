# U21 HIServices: Accessibility client and event taps

First slice of the Accessibility client API (`AXUIElement`, `AXObserver`, `AXIsProcessTrusted`) and Quartz event taps (`CGEventTapCreate`, `CGEventPost`) for Tirol guests. Original C, written from public interface facts. No Apple code, headers or artwork.

```sh
frameworks/ApplicationServices/HIServices/check.sh        # needs clang; ~4 s; prints PASS U21 host check
U21_KEEP=/tmp/u21 frameworks/ApplicationServices/HIServices/check.sh   # keep the logs
```

This is a **host** check. No guest run exists yet: the real window tree (U01) and input path (X04) are not on main, so both are stubbed under `tests/` (see Stubs).

## Layout

| Path | What |
|---|---|
| `include/HIServices.h` | Public subset: AX types, errors, attribute/action/notification names, CGEvent types, fields, tap locations; app-side provider hook `HIAXPublish`; `HIServicesPump`. |
| `AX.c`, `Events.c`, `Wire.c`, `Internal.h` | Freestanding C11 core (no libc). Builds as an arm64 Mach-O object. |
| `Ports.h` | The only way the core reaches the system: self pid, trust lookup, app/event sockets with kernel peer pid, read/write/wait, `HIPortUnsupported`. |
| `tests/` | Host ports, CoreFoundation stub, event router (X04 stub), fixture app (U01 stub), helper, forged raw client, expected logs. |
| `vectors.json` | Machine-readable scenario: steps and expected log files. |

## Trust

Trust is a per-app guest setting, **off by default**: the file `$TIROL_AX_DIR/trusted` lists host identities (one per line); absent means nobody. It is enforced twice:

- the client library: `AXIsProcessTrusted` false → every AX call returns `kAXErrorAPIDisabled` (-25211) and `CGEventTapCreate` returns NULL;
- the target side, independently: the app checks the **kernel peer pid** of every request (not anything the client says) and the event router checks the tap owner. The forged client `tests/raw.c` bypasses the library and is still refused.

The setting is re-read on every call, so revocation is live (the scenario revokes and re-runs).

## Wire protocol v0

ASCII lines, LF, single-space fields, first field `v0`, strings as lower-case hex (`-` empty), at most 1024 bytes and 12 fields.

- client → app: `L id elem` attribute names, `C id elem` action names, `Q id elem attr`, `P id elem action`, `A`/`D id elem notif` add/remove notification. Reply `R id err kind payload` with kind `n` none, `s` string, `e` element list, `u` element, `b` bool, `l` name list. App → client `E elem notif`.
- tap/app ↔ router: `F` focus, `T tapid loc place opts mask` → `K tapid err`, `X tapid 0|1` enable, `U tapid` remove, `I loc t=<dec> k=<hex2> f=<hex>` inject (X04 record grammar). Router → tap `V seq tapid t= k= f=`, answered `W seq pass t= k= f=` or `W seq drop`; `Z tapid reason` disables a tap that did not answer within 1 s. Router → focused app `k t= k= f=`.

## Evidence (host)

Scenario, each a separate process: untrusted helper refused (AX and tap); forged raw query and forged tap refused; helper trusted; helper lists the fixture app's window titles (`Main`, `Inspector`), reads the button, presses it with `AXPress`, receives `AXTitleChanged` through `AXObserver`; a tap sees six key events (two posted by `CGEventPost`, four injected through the X04 stub) and rewrites kVK `0x00`→`0x0b`; the app receives the rewritten keys; forged query still refused; trust revoked; helper refused again.

Negative controls, all checked by `check.sh`:

- calls outside the implemented set trap as `T0 UNSUPPORTED 0 <symbol>` with exit 77 (`ax_setattributevalue`, `cg_eventtapcreateforpid` exercised; every token matches `[0-9a-z_]{1,32}`);
- three mutant builds must each diverge from the expected logs: app skips its trust check (`no_server_trust`), router ignores the tap's rewrite (`ignore_tap_result`), app never posts notifications (`no_notify`).

`tests/expected/*.txt` were produced by a run of this implementation and hand-reviewed line by line against the assignment; they are not an independent oracle.

## Stubs

Speculative start; these stand in for prerequisites not yet on main and are test-only:

- `tests/CoreFoundation/` + `tests/cf.c`: minimal CF (retain/release, CFString, CFArray, CFBoolean, CFSTR, type registration).
- `tests/ports.c`, `tests/hostports.h`: host Ports over Unix sockets in `$TIROL_AX_DIR`; host identity is the basename of `/proc/<pid>/exe`; peer pid from `SO_PEERCRED`.
- `tests/evserver.c`: X04 input injection plus window-server tap chain and focus delivery.
- `tests/app.c`: U01 window tree (app `Fixture`, windows `Main`, `Inspector`, button `OK`).
- `HIServicesPump(ms)` stands in for CFRunLoop sources; the tap's `CFMachPortRef` is a local stand-in type.

## Limits

- Implemented: see `include/HIServices.h`. Not implemented (trap): set attribute, element at position, parameterized attributes, messaging timeout, remote notification check, generic event fields, non-key `CGEventPost`, per-pid taps and posting.
- System-wide element returns `kAXErrorNotImplemented`. No `AXValue` (points, sizes). Keyboard events only.
- Untested paths: tap timeout (`Z`), listen-only taps, tap drop, system-wide element.
- No guest run, no CFRunLoop integration, no real U01/X04 binding.
