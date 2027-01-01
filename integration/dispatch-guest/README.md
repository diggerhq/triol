# K04-2 · upstream dispatch guest tests

Claimed on worker/K04-2 from 5e655906. [Brief](../../first-wave/next/K04-2.md).
Scope is integration/dispatch-guest only. K04, C05 and the runtime candidates
are read-only. A build or an engine test alone cannot establish guest success.

## Worker return · blocked first slice

Base 5e6559068dbce04e9e75e130d8c4aa2ba03b995a, implementation
bf1da766258a2fca39ecd7ceda4f34ab75b387f4. [Evidence](evidence.txt) records
the input SHA-256s, exact undefined symbols and C05 replies. No upstream test
reached EL0. No QEMU result, guest negative or Mac comparison is claimed.

On Linux x86-64 with Python 3, git, tar, Cargo/Rust (tested 1.99), unwrapped
Clang, ld64.lld, llvm-objdump and llvm-nm (tested 21.1.8) from the repo root:

```sh
python3 -I integration/dispatch-guest/check.py --controls
python3 -I integration/dispatch-guest/check.py
python3 policy/provenance/test_check.py
python3 policy/provenance/check.py --repo
```

The first command exits 0 only for the expected controls and refusals. The
second repeats them and exits 2 for blocked. Unexpected changes fail the
replay. Use unwrapped clang first on PATH on Nix. The script reads the
committed K04 via git archive, fetches missing pinned objects from origin,
and builds in a fresh temporary directory. Network required for I01.

Main pins Darling's libdispatch in research/darling-userland/submodules.lock
but has no runtime/dispatch. import.json selects that exact tree via I01
(281 files, Apache-2.0, notices and digests generated in temporary storage).
check.py uses the dylib builders from #388 (R02 #235 plus one-shot sources)
and #211 unchanged. Pins are in the log. C04 and C05 come from main.
PROVENANCE.json covers the original probes and report. No SDK or upstream
source is committed.

### Expected versus observed

All four need successful upstream assertions and termination under C05 in
QEMU. A skip, trap or loader refusal cannot count. First missing headers
below are for the isolated candidate includes plus Clang builtins. Subsequent
dispatch gaps were measured separately with probe.h.

| Upstream test | Result and first missing header | Independent runtime blocker and owner |
|---|---|---|
| dispatch_after.c | blocked, stdio.h (I03/L05) | R02 dispatch_time with nonzero delta and dispatch_after call r02_unsupported. The first 5.5 s bound already needs the former. |
| dispatch_timer.c | blocked, stdlib.h (I03/L05) | R02 lacks dispatch_source_set_event_handler, cancel handler and cancel. The one-shot worker sleep cannot exercise K04. |
| dispatch_read.c | blocked, sys/types.h (I03) | R02 lacks the read source type and get_data. The helper needs real file and EVFILT_READ support (F07). |
| dispatch_deadname.c | blocked, dispatch/private.h (R02) | R02 lacks Mach receive and send types and dispatch_mig_server. This upstream test checks receive alongside dead-name notifications and oversized messages (F04). |

### Stubs and reproducer

No function implementations were substituted. probe.h and temporary empty
include paths provide declaration-only diagnostics, including minimal Mach
types, libc and dispatch declarations. No optional send-possible macros.
The unmodified helpers stop at crt_externs.h and sys/poll.h with these
declarations. Strict linking the four test objects with the three dylibs
still needs the upstream harness, Blocks and libc, besides the gaps above.
These symbol lists describe this link set only.

Minimal reproducer is the dispatch_after row of check.py. Even with the
test headers supplied, the strict link lacks __Block_object_dispose. Using
-undefined dynamic_lookup **only for diagnostics** produces arm64 Mach-O
files. C05 tstart prepares its own positive fixture, then rejects each
diagnostic at A12 flat_lookup_ordinal before a launch descriptor can be
produced for it. No reason to relax A12. First failure with a complete
two-level link remains unknown. C05's sample kernel serves only exit,
write and getpid.

The six real K04 host scenarios pass. In a scratch copy only, the mutant
fires the first due timer but skips its activation exactly once per engine.
dispatch_after_on_the_workq fails at the 30 ms deadline. This establishes
sensitivity of the host scenario only. The upstream negative still requires
a passing dispatch_after routed through K04.

### Proposed children for coordinator review

- K04-2-1, runtime/dispatch (R02), implement K04-backed deadlines, block
  handlers, cancellation and read/Mach sources over K01/F07/F04.
- K04-2-2, integration/dispatch-guest, build both upstream helpers with
  I03 Darwin headers, L05 libc and L09 Blocks, strict-link the suite, then
  rerun with the C05 kernel integrating K01/K04 and L06. Repeat the identical
  dispatch_after image with the single lost activation and verify the failure.

Reviewer, independent rerun and merge commit pending coordinator review.
