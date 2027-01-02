# L16-1-3 · Swift async main

Blocked before Swift guest launch. This is the first integration slice for
[the brief](../../first-wave/next/L16-1-3.md). The shared brief and queue are
coordinator-owned. The claim and return live on worker/L16-1-3 in this PR.

Run from the repository root on Linux x86_64 with Git, curl, Python 3.12,
coreutils, Swift 6.4.2, unwrapped Clang and LLVM 19 (including ld64.lld),
Rust 1.90.0 with aarch64-unknown-none-softfloat and QEMU system AArch64.
On Nix set R02_CLANG_RESOURCE to the Clang resource root with builtin headers.

```sh
integration/swift-async/check.sh --controls
integration/swift-async/check.sh
```

When swiftc is absent, both commands print a skip for the two host Swift
cases and still run the arm64 links and executor checks. A compiler or
runtime failure with Swift installed fails the check.

The first command tests the Swift fixture on Linux, cross-links a strict
arm64 Mach-O consumer and checks the pinned executor transformation. Zero
means these controls reproduced. The default also replays C06-1's pthread
probe under local TCG and exits **2** on the known blockers. Unexpected
results fail. Scratch holds the builds and the downloaded Swift source.
See vector.json for expected bytes, status, boot count and git pins by PR.

## First divergence and ownership

1. L16-1 (#358) applies tools/executor.py via Clang's VFS. Running it on
   L15's Swift 6.4.4 source removes the Darwin job submission call, leaving
   dispatch_async_f. Its dispatch TBD also lacks the SPI. L16 (#268)
   independently compiles to a fallback caller and traps on delay.
   Replacing libdispatch alone cannot select the required path.
2. With L16-1-2 (#388), the real dispatch dylib satisfies the strict C
   consumer. Restricting exports to exactly the same set minus the SPI
   produces the named failure. This tests the link boundary only. A future
   execution trace must identify entry into the SPI for the job. Counting
   calls to dispatch_async_f is ambiguous because #388 itself calls it.
3. C06-1 (#370) mode 4 requests one worker via BSD 368 op 0x20 after
   pthread setup. The guest reports workq_stack even though the probe
   later exits 37. C06 has no worker stack or second runnable slot.
   This is a separate prerequisite probe, not a Swift boot or evidence
   about the order of future loader failures.

No Darwin Swift module build, Swift guest stdout, guest timeout or job trace
is claimed. The fixture's NEVER variant deliberately discards a continuation
without resuming it. The host harness kills it after three seconds and
requires the waiting marker, so a startup hang cannot satisfy the control.

## Proposed follow-ups

- L16-1-3-1 (runtime/swift-concurrency, after #388) restore the upstream
  job call and regenerate the dispatch link surface. Coordinate with L16
  on a single owner of enqueue and delay symbols.
- L16-1-3-2 (integration/dynamic, C06 owner) support a worker stack,
  scheduling and return. Rerun the mode 4 reproducer.
- L16-1-3-3 (integration/swift-async, after both and real guest providers)
  cross-build both fixture variants with L15, package the runtime closure,
  record the first loader or execution stop, trace job identity and check
  five T0 exits and the guest timeout.

Original fixture and checks under the repository license. No imported code
or binaries committed. The probe reads Swift's DispatchGlobalExecutor.cpp
from swiftlang/swift at L15's revision (Apache-2.0 with Swift exception),
checks its SHA-256 and runs the pinned text transformation only. Other
inputs are the repository PRs recorded in vector.json and C06-1's transitive
pins. No reference capture or license change.
