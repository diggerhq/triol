# U20 · UserNotifications

[Brief](../../first-wave/next/U20.md) · speculative portable Rust core, host
evidence only. No Cargo dependencies.

`Center` (one per app launch) models `UNUserNotificationCenter`:

- **Authorization** is granted by default on Tirol: status is `Authorized`
  before and after `request_authorization`, which always answers
  `(true, None)`.
- **Requests** carry content (title, subtitle, body, category, thread,
  user info, badge, sound) and a trigger: nil (next tick) or a time interval
  (`> 0`, and `>= 60 s` when repeating). A request with an existing identifier
  replaces the pending one. Pending, delivered, remove by identifiers and
  remove all are implemented. Time is explicit: callers pass `now_ms` and
  drive `tick`.
- **Categories and actions** replace as a set (later duplicate id wins).
  Action options: foreground, destructive, auth-required. Category option:
  custom dismiss.
- **Delegate.** In the foreground, `will_present` decides (default: present
  nothing, as with no delegate). In the background, banner + list + sound +
  badge. `did_receive` gets the action id, `DEFAULT_ACTION` for a body click,
  or `DISMISS_ACTION` for a close when the category asks for it. A plain close
  removes the notification with no callback. Activation removes the
  notification from the delivered list. Same-identifier delivery replaces the
  banner.
- **Unsupported.** `resolve(launch, selector, sink)` accepts the selectors in
  `IMPLEMENTED`. Anything else emits `T0 UNSUPPORTED <launch> un_<name>`
  (lower-case alphanumerics, `:` → `_`, cut to 32 bytes) and panics.

## Banner wire v0 (original)

Banners and replies cross the app/shell boundary as bytes described in
`src/lib.rs` (`wire`): `Show`, `Withdraw` to the shell on distnoted name
`org.tirol.un.banner`; `Activate`, `Dismiss` back on `org.tirol.un.response`.
The reply names the launch and banner key. Wrong launch, stale key, unknown
action and malformed bytes are refused before the delegate runs.
`vectors/wire.txt` (SHA-256 `e6aa3529…cfbc35`) is generated from the
independent Python model in `check.py` and checked against the Rust encoder.

## Check

```sh
frameworks/UserNotifications/check.sh
```

rustfmt, a `-Dwarnings` build, 12 tests, then `check.py`: the wire vectors,
the positive T0 transcript (must pass) and the unsupported transcript (must
fail, naming `un_setbadgecount_withcompletionh`). Last run:
`evidence/check.log`.

## Stubs (tests/stubs/mod.rs)

- **Y03 distnoted** (#245): `Bus`, an in-order named post queue.
- **X03 shell banner** (#199): `Shell` decodes banners, renders a text line,
  and clicks or closes them. X03's `HostEvent::Notify { launch, text }` has no
  action buttons and no click-back, so this part has no real counterpart yet.
- **Guest serial**: `Serial` writes T0 records of the simulated app
  (launch 2) and shell (launch 1). These transcripts are host simulations,
  not guest runs.

## Not done

No Objective-C bindings or completion-handler blocks, no guest run, no
calendar/location triggers, text-input actions, attachments, badge count,
provisional authorization, or persistence across launches.
