# runtime/swift-concurrency (L16-1)

Builds `libswift_Concurrency.dylib` for arm64-apple-macosx on a Linux host
from the Swift tag that L15 pins (swift-6.4.4-RELEASE), with the global
executor on dispatch. It links against TBDs of L15's `libswiftCore` and R02's
`libdispatch`.

```sh
tools/build.sh        # -> work/out/libswift_Concurrency.dylib (about 15 min L15 + 10 min here)
./check.sh            # all gates, including two clean rebuilds
REBUILD=0 ./check.sh  # grade the existing build only
```

Nothing upstream is committed. `work/` is git-ignored.

## How

1. `pins.tsv` pins the unmerged L15, R02 and L16 worker commits. `build.sh`
   extracts them to `work/refs` and runs L15's `tools/build.sh`, which
   provides the toolchain, the Swift checkout at the tag, the header-only
   sysroot and `libswiftCore.dylib`.
2. The Concurrency sources are imported through I01 using
   `import/swift-concurrency.json` and `tools/import.py`. `import.py` adds a
   gate that I01 lacks: every file whose header says "with Runtime Library
   Exception" must be recorded as `Apache-2.0 WITH Swift-exception`.
   Otherwise it reports `MISSING_RUNTIME_EXCEPTION`. The build then requires
   the synced Concurrency tree to be byte-identical to the import.
   After verification, `tools/executor.py` creates a Clang file overlay for
   DispatchGlobalExecutor.cpp. It omits only the unavailable Swift job fast
   path and keeps Swift's own `dispatch_async_f` fallback. The checkout and
   import stay untouched.
3. `Runtimes/Core` is configured with L15's toolchain file and flags, plus
   `-DSwiftCore_ENABLE_CONCURRENCY=ON -DSwiftCore_CONCURRENCY_GLOBAL_EXECUTOR=dispatch`.
   The `swift_Concurrency` target is built, and the final link is redone
   against `libswiftCore.tbd` made from L15's dylib (`tools/tbd.py dylib`).
4. System libraries come from the link stubs in `tests/stubs/tbd`, made by
   `tools/tbd.py system` from L15's stubs plus the Concurrency objects'
   imports. `libdispatch.tbd` is R02's 45 exports plus the 7 names in
   `tests/stubs/dispatch-gap.txt` that R02 does not implement yet.

## Gates (`check.sh`)

- Two clean builds give the same sha256 (`ZERO_AR_DATE=1`).
- The exports equal the recorded public list: upstream
  `test/abi/Inputs/macOS/arm64/concurrency/baseline` plus the `Added:` lines
  minus the `Removed:` lines in `test/abi/macOS/arm64/concurrency.swift` at
  the tag. All of `tests/required-exports.txt` is present.
- The load commands are libobjc.A, /usr/lib/system/libdispatch, libswiftCore,
  libc++.1 and libSystem.B. The install name is
  /usr/lib/swift/libswift_Concurrency.dylib.
- The stubs regenerate identically, and the R02 gap is unchanged.
- `tests/job.c` proves R02 still lacks `dispatch_async_swift_job`; once R02
  exports it, revisit the overlay. The dylib must import `dispatch_async_f`
  and must not import `dispatch_async_swift_job`.
- L16's pinned minimal link (`executor.c` with its own clang/ld64.lld
  commands) resolves against this dylib's TBD and R02's exports. Negative:
  dropping each Concurrency name it uses makes the link fail, naming that
  symbol.
- I01 import: passes with the exception recorded. Negative: a spec without
  the runtime exception is rejected.

## Stubs and open gaps

- L15, R02 and L16 are unmerged. The build uses their pinned worker commits.
- A11's allowlist (`policy/provenance/policy.json`) lacks
  `Apache-2.0+WITH+Swift-exception`. The import passes only with
  `--policy-stub`, and `check.sh` prints the unstubbed result as a known gap.
- I01 fingerprints `LICENSE.txt` as plain `Apache-2.0` and drops the
  exception. The spec's override and the `import.py` gate compensate.
- R02 lacks `dispatch_source_set_timer`,
  `dispatch_source_set_event_handler_f`, `dispatch_walltime`,
  `_dispatch_source_type_timer`, `dispatch_assert_queue$V2`, `voucher_adopt`
  and `voucher_copy`. These seven link stubs still need R02 implementations.
- Nothing has run on a guest yet; this is link-level evidence only.
