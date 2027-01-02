# Y02 preferences daemon

Run `system/prefs/check.sh` from the repository root on Linux with the pinned
Rust toolchain, clippy and Python 3. The default library is no_std + alloc.
The optional unix-fs feature adds a std backend for private Unix directories.
The check uses a temporary home and never touches the invoking user's preferences.

One daemon owns a home and host UUID. Check in `proto::SERVICE` through F05,
construct `store::Prefs` with an Fs backend and serve its receive right with
`server::serve_one`. Only a trusted system instance may enable any-user writes.
Use `Client::new` with the bootstrap lookup result and a private reply port.
The wire layout is in src/proto.rs. This is a Tirol v0 interface, distinct from XPC.

SET updates one key in service queue order. A client sees its writes immediately.
Other cached clients refresh on synchronize or by observing and polling a domain.
SYNC merges pending changes, including removals, over the latest readable file.
A failed replacement keeps those changes pending. A single daemon serializes
requests. There is no locking against an unrelated writer between read and rename.
Clients must synchronize before exit for durability. Managed preferences are off.

The search order and paths are pinned in tests/smoke.rs. Resolve the current
application to its bundle ID before calling. Only binary plists are supported.
Limits include 256 domains, 4096 dirty keys per domain, 16 observers, 1 MiB per
encoded file, 65536 expanded objects and 64 levels. A single SET must fit F05's
256-byte message including headers. READ uses 192-byte chunks. Invalid requests
return errors. Unknown RPCs additionally invoke Runtime::unsupported.

## Evidence and stubs

Host tests exercise F04 IPC and F05 bootstrap. Two tasks queue SYNC together
for 64 rounds. Both caches and the persisted values must match an independent
model after each round. The mutation check builds disposable copies and demands
specific failures. tests/disk.rs reopens a real Unix file and checks its bytes
with plistlib. The seven vectors are local examples. Mac key ordering, visibility
timing and the any-user ByHost path remain unverified.

- tests/common/mod.rs supplies Y01 launchd service registration and task startup,
  B05 scheduling, the Mach trap driver, T0 capture and MemFs with fault injection.
- tests/common/cf.rs supplies R03 CFPreferences calls using Rust Value for CFPropertyList.
- The guest still needs BSD filesystem and trap adapters, a launchable daemon
  and a real CF bridge. Reproduce the missing inputs with
  `git ls-tree HEAD system/launchd frameworks/CoreFoundation` at the worker commit.
  There is no guest or Mac result. See evidence/check.log for host results.
