# D03-3 · First divergence on disclosed D01 cases

Claimed on worker/D03-3 against 96583e9a for the [brief](../../first-wave/next/D03-3.md).
The coordinator owns the shared brief. Evidence and return live here.

## Reproduce

Run `integration/jq-run/check.sh` from the repository root with Python 3.10+,
git, curl, sha256sum, rustup 1.90.0 (aarch64-unknown-none-softfloat), Clang
and ld64.lld 19+, and qemu-system-aarch64 supporting virt-8.2. The script
prints build hashes and serial logs. To save a candidate, add
`--emit /tmp/new-table.json` with a fresh path. It still compares every
field against [table.json](table.json). Use `--table PATH` to test another
claim. No binaries are checked in.

The input set is pinned to the disclosed D01 primary manifest. Before
building, the runner checks stdin and every relative file against both
slides on both D03-2 probe boots. It reads D03-1's ordinal and owner
inventory and D03-2's probe evidence by digest from the tree, local Git
objects or the exact GitHub revisions in the table. A03 acquires the
release and checks its hash. The build embeds a byte-for-byte copy.

The test adapter stages C06 in a temporary directory. It replaces the
synthetic launch queue with one launch per boot on slide set B, avoiding
an overlap between the main image and libSystem on set A. The reserved
input page selects a case and provider presence. The guest store contains
only the target, C05 dyld and (except in the control) protected C04
libSystem. The adapter supplies argv and empty env to C05, seeds the VFS
before launch and supplies stdin to C06's descriptor setup on task entry.
The C05 protected launch, planner, provider, file implementation and MMU
are unchanged. This uses C06's ordinary diagnostic path without optional
signature enforcement. A changed source anchor or new stop requires review.

## Worker return

- D03-3, worker/D03-3, base 96583e9a. Result commit and reviewer handoff
  in [PR 487](https://github.com/diggerhq/triol/pull/487). Changes confined
  to this directory (check script, test adapter, runner, table and provenance).
- Linux x86-64, Python 3.14.11, Rust 1.90.0, LLVM 21.1.8, QEMU 11.1.2,
  virt-8.2 TCG, one max CPU, 512 MiB. Run the script above and
  `python3 -B policy/provenance/check.py --repo`.
- First divergence reproduced twice for all 15 cases. Compatibility counts
  are 0 pass, 0 fail, 0 unsupported, 15 blocked, 0 flaky. No jq code ran.
  The first case normal-add expects stdout 360a and exit 0. It stops at
  zero mapped pages with the trace below. Each row hashes the diagnostic
  transcript from T0 BOOT through END, with LF line endings.
- D03-1 import index 0 is a required ctype-locale data symbol, ordinal 1.
  Route to L05 for the ABI object and C04 for export through libSystem.
  Re-run after that fix. Which import or execution path comes next is
  unknown. No new child requested. G2 and native parity remain ungraded.
- Removing the sole dylib for normal-add changes the diagnostic to
  MissingDylib and the fault to MISSING_DYLIB. Both paths clean up.
  Changing only the first table cause fails comparison.
- Original Apache-2.0 harness. Release provenance and license evidence
  remain in the [A03 manifest](../../research/targets/manifests/jq-1.8.2-macos-arm64.json).

```text
T0 BOOT 14
TIROL DIAG BASELINE frames=0 tables=0
TIROL DIAG INPUT index=0 provider=true
TIROL DIAG REFUSED launch=1 status=fail pages=0 Load(Plan(PlanError { image: "/bin/target", kind: UnresolvedSymbol, detail: "__DefaultRuneLocale in /usr/lib/libSystem.B.dylib" }))
T0 START 1
T0 FAULT 1 UNRESOLVED_SYMBOL
T0 CLEAN 0 0
T0 END
```
