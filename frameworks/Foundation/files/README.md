# N04 — Foundation files, bundles and defaults

Speculative Rust host slice, Apache-2.0. No Objective-C symbols or guest runtime yet.
Run from the repository root on Linux with Rust 1.90+ and Python 3.

```sh
frameworks/Foundation/files/check.sh
git fetch origin worker/Y02
frameworks/Foundation/files/check-y02.sh
```

The first check runs without Y02. A temporary copy reverses preferred languages
and must fail the French-first assertion. The second requires Git object
`f9447bc996d2bd1758860fed39610f33f130ce1c` from Y02. It assembles a temporary
integration test using that revision's Cargo manifest, client, daemon, binary
plist decoder and test harness with the checkout's MIG, Mach and memory.
No dependency is downloaded by either script. Two simulated clients exchange
the localized string, synchronize, and exercise removal, global fallback and
a failed atomic replace. Python plistlib independently writes Info.plist.
The test uses Y02's in-memory storage, bootstrap and task harness on Linux.

## Scope

- File manager and handles use std on the host. Reads of entire files cap at
  1 MiB. Handles close by ownership transfer and drop. Call synchronize to
  observe flush errors. Process info snapshots the host PID, argv and environment.
- File URLs accept absolute UTF-8 paths up to 1023 bytes. The private N04 v0
  path reference checks existence only. It cannot track moves or confer access.
  Native bookmark data calls a diverging unsupported hook. Only the test panic
  exists today. Kernel T0 reporting is still required.
- Bundle lookup supports Contents/Resources and flat roots with Info.plist,
  exact file names, global resources first, up to 64 ordered language tags
  with suffix stripping, then development region and Base. No alias mapping,
  localized strings tables, XML decoder or symlink confinement. Use trusted
  fixture trees. Lookup expectations are hypotheses from public API facts.
- Defaults checks arguments, Y02's app/global user/host search, then registration.
  None removes a persistent key. Errors propagate. No suite search lists or
  notification bridge. Standalone tests substitute string maps and key=value
  metadata. The Y02 check uses real binary property lists.

## Reference handoff (unrun)

In a future authorized disposable native profile, from this directory use
`python3 -I tests/fixture.py "$PWD/Demo.app" binary` in a fresh scratch copy.
Build tests/probe.m with ARC and Foundation for arm64. Launch separately with
the absolute Demo.app path followed by `-AppleLanguages '(fr,en)'` and
`-AppleLanguages '(en,fr)'`. Capture the original executable, profile, files
and both transcripts before guest replay. Expected lines are Bonjour and Hello.
The minimal missing call is `[NSBundle bundleWithPath:path]` in tests/probe.m.
There is no N02 NSString bridge or exported NSBundle on this base.
The host assertions cannot grade this probe.

Sources are original, using public interface facts from Apple's Foundation
[Bundle](https://developer.apple.com/documentation/foundation/bundle),
[UserDefaults](https://developer.apple.com/documentation/foundation/userdefaults)
and file APIs, and the in-tree K05 and Y02 interfaces. No imported source or
third-party notices. See PROVENANCE.json.
