# D03-2 · jq input delivery

Claimed on `worker/D03-2` against `ff8b4e76` for the
[D03-2 brief](../../first-wave/next/D03-2.md). Scope is the disclosed
D01 primary manifest only. The probe tests transport independently of jq.

Run `integration/jq-inputs/check.sh` from the repo root with rustup 1.90.0
(aarch64-unknown-none-softfloat), Python 3.10+, Clang and ld64.lld 19+,
and qemu-system-aarch64 with virt-8.2. Builds live in a temporary directory.
The pinned vector is [D01 primary](../../qa/external/cases/jq-1.8.2-macos-arm64.json).
Review its digest and guest filenames together if the corpus changes.

For each case the harness embeds stdin.bin via C06 stdin-fixture, including
zero-length stdin. Only slurp-file enables file-fixture. C06 currently
seeds a fixed guest name. In a disposable kernel copy, tests/guest.py
changes that single byte string from data.bin to in.json. The image slot
on the build host stays data.bin. Remove this test adapter when C06/F01-1
exposes a configurable guest name. No VFS, syscall or provider is mocked.

The same compiled arm64 Mach-O runs on both C06 slides per boot. It reads
fd 0 and opens in.json when available, checking absent.json returns ENOENT.
It writes name, decimal length and SHA-256 to stdout. The host compares
the exact bytes with hashlib from the original vector, checks all T0
records including C06's cleanup launch and deliberate bad fixup, and
reboots the same ELF with a fresh challenge. A separate boot flips bit 0
of the first packed file byte and must match the mutated digest while
failing the original comparison by name on both slides.

[evidence.jsonl](evidence.jsonl) records one v0 row per QEMU boot with
the ELF digest, challenge and both decoded stdout streams. Reproduce with
`integration/jq-inputs/check.sh > /tmp/jq-run.txt` then
`grep '^{' /tmp/jq-run.txt`. Challenges vary and ELF hashes depend on
build paths and tools. See the PR for the worker return and CI row.
