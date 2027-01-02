# frameworks/ServiceManagement (U19)

`SMAppService` (`mainApp`, `loginItem`, `agent`, `daemon`: register, unregister, status)
and the legacy `SMLoginItemSetEnabled`, over launchd jobs (Y01) and bundle lookup (Y04).
Crate `tirol-servicemanagement`: `no_std` + `alloc`, no unsafe code, no dependencies.

```sh
frameworks/ServiceManagement/check.sh   # fmt, clippy, host tests, vector, aarch64 build, planted bugs
```

## Status

| Gate | Result |
|---|---|
| Host tests over stub Y01/Y04 (15 tests) | pass |
| `vectors/v0.txt` replayed by `tests/vector.rs` (36 steps) | pass |
| Planted bugs (`tools/mutants.py`) | 11/11 killed |
| `aarch64-unknown-none-softfloat` library build | pass |
| Positive: guest app registers a login item and an agent, session restart, launchd starts both, status enabled, unregister removes them | host pass (`login_item_and_agent_survive_session_restart`, vector); guest run **blocked**: needs Y01 launchd and Y04 on main, an Objective-C/Swift binding (R01, N tickets) and a guest session restart path |
| Negative: a call outside the implemented set traps as `T0 UNSUPPORTED <launch> sm_<name>` and the check catches it | host pass (`unsupported_symbol_traps_and_fails_the_check`, vector); guest run **blocked** as above |

## Design

- **Store.** Registrations are kept in `/private/var/db/tirol/ServiceManagement/registrations.v0`
  (format in `src/store.rs`: header `tirol-sm v=0`, one hex-encoded record per line). Every call
  reads it, acts and writes it back before returning. A malformed store is an error
  (`kSMErrorInternalFailure`), never read partly.
- **Restart.** `login()` replays the user's approved registrations into `gui/<uid>`; `boot()`
  replays approved daemons into `system`. launchd state is derived from the store.
- **Targets.** `mainApp` runs the main executable. `loginItem(id)` finds the app in
  `Contents/Library/LoginItems` whose bundle id is `id`. `agent(name)`/`daemon(name)` read
  `Contents/Library/LaunchAgents|LaunchDaemons/<name>` and take `Label`, `BundleProgram`
  (relative to the app), `Program` or `ProgramArguments[0]`, and `RunAtLoad`. Login items and
  the main app run at load. Path components are checked; `..` and `/` never escape the bundle.
- **Ordering.** The store is written before launchd loads a job; a failed load removes the
  record again. Registering while `gui/<uid>` is not open succeeds and loads at the next login.
- **Symbols.** `ServiceManagement::call(symbol)` gates every entry point against
  `symbols::IMPLEMENTED`. Anything else records `T0 UNSUPPORTED <launch> sm_<name>`: `name` is
  the symbol lower-cased with non-alphanumerics as `_`, truncated to the contract's 32 bytes
  (e.g. `SMJobBless` → `sm_smjobbless`).

## Project choices pending Mac measurement

1. `status` values are `SMAppService.Status` raw values (0 notRegistered, 1 enabled,
   2 requiresApproval, 3 notFound). Error codes follow the public `kSMError*` numbering:
   2 internal, 6 job not found, 7 service unavailable, 8 plist not found, 10 invalid plist,
   12 already registered.
2. A missing login item fails with 6, a missing or unsafe plist name with 8, a process with
   no main bundle with 7.
3. `daemon.register` succeeds with status `requiresApproval`. `approve()` stands in for the
   Login Items pane of System Settings; it is not ServiceManagement API.
4. `SMLoginItemSetEnabled` is idempotent: enabling an enabled item and disabling an absent
   one return true. Its registrations are separate from `loginItem`'s, and a label already
   registered either way is refused.
5. A label is unique per domain across all registrations.

## Stubs

All under `tests/stubs/mod.rs`, test configuration only: `FakeBundles` (Y04 bundle lookup and
bundle file reads), `FakeLaunchd` (Y01 domains, load/unload, RunAtLoad starts), `MemFs` (the
durable guest file system, kept across a simulated restart), `TrapLog` (serial sink) and
`success_run_passes` (the check rejecting any `T0 UNSUPPORTED`). The traits they implement
are in `src/iface.rs`: `Bundles`, `LaunchdJobs`, `Fs`, `Trap`.

## Not implemented (traps)

`SMJobBless`, `SMJobSubmit`, `SMJobRemove`, `SMJobCopyDictionary`, `SMCopyAllJobDictionaries`,
`statusForLegacyURL:`, `openSystemSettingsLoginItems`, the completion-handler variants and
everything else outside `symbols::IMPLEMENTED`.

## Sources

Original code from public documentation: Apple's ServiceManagement reference
(`SMAppService`, `SMAppService.Status`, `SMLoginItemSetEnabled`, SMErrors numbering) and the
launchd.plist key reference. No Darling, Apple or other imported code; see `PROVENANCE.json`.
