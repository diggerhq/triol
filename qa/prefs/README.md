# Y02-1 preferences QA

Claimed on worker/Y02-1 for [the ticket](../../first-wave/next/Y02-1.md).
Scope is Linux host evidence against Y02 #280 at
5520bf317a9f9a7a8678dd558ec952ae3ade2664. Only qa/prefs is owned here.

Run from the repository root with Git, Bash, tar, Rust/Cargo and Python 3.

```sh
qa/prefs/check.sh
qa/prefs/check.sh --ns-repro  # expected failure (exit 101) until N04 integration
```

The runner fetches the exact commit if missing, exports its crates into a
temporary directory and runs Cargo offline. The source checkout stays intact.
The negative control reverses the user loop in a second copy and requires the
specific rank mismatch. The FAILED line in [check.log](evidence/check.log)
belongs to this deliberate mutation.

The eight-bit mask indexes current user before any user, application before
global within a user, and current before any host within each pair. A second
client reads every subset after synchronization. The suite also checks the eight
literal paths, both writer orders with deletion, and Y02's 64 rounds of queued
syncs. UnixFs must preserve a prior file on a temporary-name collision and retry
without losing dirty keys. A preexisting descriptor must retain the old bytes.
Python plistlib compares the replacement against [vector.json](vector.json).
This covers one daemon, excluding unrelated simultaneous filesystem writers,
power loss and Mac compatibility. Any-user ByHost follows Y02's provisional path.

## Foundation boundary

N04 owns NSUserDefaults. A test-only argument dictionary overrides the Y02
lookup and a registration dictionary supplies missing keys. Only the persistent
lookup is real. Passing the two NS names as CF application identifiers instead
returns 20 and no fallback where Foundation should return 10 and 30
([reproducer](evidence/ns-repro.log)). This demonstrates the missing layer,
not a defect in CFPreferences. Replace the stub with N04 when available.
Y02's common harness supplies task setup, scheduling, trap driving, bootstrap,
T0 capture and MemFs. Tests call the Rust client directly, bypassing R03.
