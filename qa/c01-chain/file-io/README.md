# F01-1-1 public host replay

Run `qa/c01-chain/file-io/check.py` from the repository root with Python
3.10+ and host Cargo/Rust (tested on Linux x86-64). Each build copies only
the checked-out adapter and kernel crate sources and manifests to scratch.
Cargo runs locked and offline. No fixture file or build product is retained.

Each v0 TSV row is one SVC 0x80 in the same task. Columns give the name,
x16, x0–x2, expected carry and expected x0. The runner resolves symbolic
addresses in a 16 KiB A06 mapping. The next page is unmapped. It returns
the registers and a freshly poisoned 1024-byte window with two guard bytes.
The verifier launches the runner itself, tracks offsets per open descriptor
and compares every byte, including untouched space on short reads and errors.
The split read starts after EFAULT, so an incorrect offset commit is visible.

The host records A06 hardware actions without applying them. F01-1 has
no abort callback. A host caller records an F06-1 abort on non-resume
(including a deliberately unhandled getpid probe), ending that replay.
No guest abort, signal delivery, private replay or gate is tested.

Three independent scratch builds corrupt a byte, succeed on a freed
descriptor or remap EISDIR to ENOENT. Each must build and run and fail
at its assigned row. A stale source anchor is a harness error.

Original Apache-2.0 tests based on the ticket, v0 contracts and in-tree
F01-1, B02 and A06 APIs. Only the public normal-open-fixture data.bin
from fixtures/native/cases.json is decoded. Its SHA-256 is pinned in check.py.
