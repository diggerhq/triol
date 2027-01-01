# system/launchd (Y01)

PID 1 for Tirol: the bootstrap namespace, job loading from launchd.plist files, on-demand
Mach service launch, XPC service bundles, per-user session domains and a `launchctl`
subset. Crate `tirol-launchd` (`no_std`, no unsafe code).

Apple's launchd-842.92.1 (Apache-2.0) is imported and pinned through I01 in
`third_party/launchd-842` (spec `import/launchd-842.json`, tree_sha256 `9153d6fd…`).
It is the behavioural reference. The Rust code is original: building the C sources for
the guest needs a libSystem userland (L tickets), so nothing in `third_party/` is compiled.

```sh
system/launchd/check.sh     # fmt, clippy, tests, aarch64 build, vector model, I01 check, mutants
```

## Status

| Gate | Result |
|---|---|
| Host tests over F04's trap layer (27 tests) | pass |
| `vectors/v0.json` replayed through F04 and checked by the independent `vectors/model.py` | pass (7 cases, 30 steps) |
| Planted bugs (`mutants.py`) | 23/23 killed |
| I01 import check | pass |
| Positive gate: Mac-built daemon/client pair from plists, started on demand, matching the Mac | **blocked**: needs a guest run (EL0 Mach dispatch A07/B03, F06 spawn, K04 kevent) and a Mac capture. The host tests run the same scenario with Rust stand-in programs; that is not the gate. |
| Negative control: undeclared look-up returns `BOOTSTRAP_UNKNOWN_SERVICE` (1102) | host pass (`undeclared_service_is_unknown`, vectors); guest run **blocked** as above |

## Layout

- `src/plist.rs`: XML and `bplist00` readers. Limits: 1 MiB, depth 32, 65536 binary objects, cycle detection.
- `src/job.rs`: domains (`system`, `user/<uid>`, `gui/<uid>`, `pid/<pid>`), launchd.plist → `Job`, LaunchAgent session types, XPC bundle `Info.plist` → `Job`.
- `src/launchd.rs`: `Launchd`, the server: domains, jobs, service ports, `check_in2` (402) and `look_up2` (404), demand launch, exits and KeepAlive, boot, login and XPC attach.
- `src/launchctl.rs`: the subset `bootstrap`, `bootout`, `enable`, `disable`, `kickstart [-k] [-p]`, `print`, `list`, `load/unload [-w]`, `blame`, `managerpid`, `version`.

## Behaviour (launchd-842 rules)

- **Boot.** The system domain loads `/System/Library/LaunchDaemons` and `/Library/LaunchDaemons`.
- **Login.** `login(uid)` opens `user/<uid>` and `gui/<uid>`. LaunchAgents go to `gui/` when `LimitLoadToSessionType` is Aqua (the default) and to `user/` when it is Background.
- **Search order.** `pid/<pid>` → its parent; `gui/<uid>` → `user/<uid>` → `system`.
- **Declared services.** Every declared MachService gets a port at load, so it can be looked up before its job runs. A message queued on an idle service launches the job.
- **`check_in2`.** It searches only the caller's domain.
  - A caller that is not the owning job gets NOT_PRIVILEGED (1100).
  - A second check-in gets SERVICE_ACTIVE (1103).
  - The reply moves the receive right. The check-in is committed only once the reply is delivered.
- **`look_up2`.**
  - It searches the caller's pid domain (if the caller is a job with XPC services) and then the chain.
  - A service that is HideUntilCheckIn and not yet checked in is UNKNOWN (1102). So is a service whose job is disabled.
- **XPC bundles.** `attach_xpc_services(owner, parent, app)` registers `<app>/Contents/XPCServices/*.xpc` in `pid/<owner>` (ServiceType Application) or `gui/<uid>` (User). The pid domain closes when the owner exits.
- **Exits and KeepAlive.** A KeepAlive job restarts on exit. After 3 consecutive runs without a check-in it is throttled, and so is demand.

## Deviations from macOS (first divergences)

1. **Caller identity.** XNU's launchd reads the caller from the audit trailer, which F04 lacks. Here each job gets its own bootstrap port, and the caller is the port a request arrives on.
2. **Service ports after a daemon exits.** F04 has no port-destroyed notifications, so a daemon's service port dies with it. launchd makes a new port, and later look-ups and demand work. Send rights clients already held become dead (`MACH_SEND_INVALID_DEST`), whereas on the Mac they keep working. Covered by `on_demand_pair_declared_in_plist`.
3. **No XPC pipe.** Current libxpc asks launchd most things over the XPC pipe (`msgh_id 0x10000000`), including look-ups. That protocol is not implemented: it is answered with MIG_BAD_ID and `T0 UNSUPPORTED ld_xpc_pipe`. Only the MIG `job` subsystem routines 402 and 404 are served.
4. **No dynamic check-in.** A non-strict check-in of an undeclared name is refused (`ld_dynamic_check_in`), where launchd-842 creates the service.
5. **Overrides are not persisted.** `enable`/`disable` last until launchd restarts.
6. **launchctl output is unverified.** Its text and exit codes (113 no such service, 17 exists, 119 disabled, 1 not permitted, 64 usage) are written from launchd-842's launchctl and were not compared with a Mac.
7. **No clock.** The throttle counts failed runs instead of using ThrottleInterval seconds.

## Unsupported (reported as `T0 UNSUPPORTED <what>`)

- **MIG routines.** Other `job` subsystem routines report `ld_<routine>` (for example `ld_reboot2`). Unknown ids report `ld_msgid_<id>`. Also: `ld_xpc_pipe`, `ld_check_in_flags`, `ld_dynamic_check_in`, `ld_look_up_per_pid`, `ld_look_up_instance`, `ld_look_up_flags`.
- **plist keys.** `ld_startinterval`, `ld_startcalendarinterval`, `ld_watchpaths`, `ld_queuedirectories`, `ld_startonmount`, `ld_sockets`, `ld_launchevents`, `ld_inetdcompatibility`, `ld_softresourcelimits`, `ld_hardresourcelimits`, `ld_rootdirectory`, `ld_sessioncreate`, `ld_bundleprogram`, `ld_limitloadtohosts` (and the other LimitLoad host/hardware keys), `ld_enableglobbing`, `ld_keepalive_dict`, `ld_drainmessages`, `ld_session_type`.
- **XPC bundles.** `xpc_service_type` (ServiceType other than Application or User), and JoinExistingSession.
- **launchctl.** `launchctl_<verb>` for any other verb, `launchctl_kickstart_s`, `launchctl_load_flags`.

Keys accepted without behaviour are listed in `job.rs` `IGNORED` (logging paths, nice, process type, and similar).

## Stubs

- **Process creation (F06 `posix_spawn`, PR #166, not merged).** `Host::spawn` stands in for it. In tests, `tests/common/mod.rs` creates an F04 task and installs its bootstrap send right with `Ipc::insert_send` (the B05 launcher stand-in). Programs are Rust functions, not binaries.
- **Process exit and `wait4` (F06).** The test harness calls `Launchd::exited(pid, status)`.
- **Signals (F06).** `Host::kill` is recorded by the harness, not delivered.
- **Demand detection (K04 kevent `EVFILT_MACHPORT`).** `Host::pending(port)`: F04's `Ipc::queued` in tests.
- **Files (guest VFS).** The `Fs` trait: an in-memory map in tests.

## Evidence

- `evidence/check.log` is the output of `check.sh`.
- The fixtures are generated by `fixtures/gen.py` with Python's plistlib. They match the form macOS writes (XML with the Apple DOCTYPE, and bplist00) but are **not** captured from a Mac.
