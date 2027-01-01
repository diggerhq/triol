# U13 Combine (speculative)

Combine for Tirol, built from OpenCombine (MIT). This is speculative: U13
needs L16 (Swift overlays and Concurrency), which is not on main, so the
work here runs on a Linux host with the open-source Swift toolchain. The
merge waits for L16.

## What runs today

`check.sh` (needs `swift`, `python3`, `git`, `nm`; on Debian trixie
`apt install swiftlang`, which is Swift 6.0.3):

| Step | Pass means |
|---|---|
| I01 import check | `third_party/OpenCombine` matches its `PROVENANCE.json` |
| OpenCombine tests | the pin's own suite (publishers, subjects, operators, schedulers, helpers) passes: 1574 tests, 0 failures, 1 skipped |
| `combine-probe` | a deterministic trace of publishers, subjects, operators and schedulers equals `probe/expected/linux-opencombine.txt` |
| `cancel-probe real` | no subscriber receives a value after cancel (subjects, operator chains, merge, share, sequence demand, sink, `receive(on:)`) |
| negative control: rogue | a test-only publisher whose `cancel()` does nothing is caught (`VALUE_AFTER_CANCEL rogue 2`, exit 1) |
| negative control: mutant | OpenCombine with `PassthroughSubject`'s cancel broken (`negative/*.patch`, applied to a temp copy) is caught |
| ABI facts | `abi/export-check.sh` still exports exactly the corpus symbols `abi/combine-binds.json` says it does |

`U13_SKIP_ABI=1` skips the last step (one extra release build).
`U13_WRITE_EXPECTED=1` rewrites the expected trace.

## The pin

`import/opencombine.json` pins
[OpenSwiftUIProject/OpenCombine](https://github.com/OpenSwiftUIProject/OpenCombine)
at `4348b707`, imported with I01 (`third_party/OpenCombine/PROVENANCE.json`,
`NOTICE`, `SPDX.json`, `LICENSES/`). Why this fork: the ticket says Darling's
fork is newer, but `darlinghq/OpenCombine` equals upstream `1c6f02c`, which
lacks `merge` and `combineLatest`. The OpenSwiftUIProject fork is upstream
plus 30 commits (Merge, CombineLatest, Zip and throttle fixes), 0 behind.

The vendored tree is unmodified. The pin declares swift-tools-version 6.3;
the check builds a temp copy with the declared version lowered to 6.0,
which builds and tests cleanly on 6.0.3. (Recording that as an I01
`modifications` patch fails: I01's `git apply --directory .` rejects every
path with `invalid path './Package.swift'`; reported to the coordinator.)

One file is Apple's own Apache-2.0 open source:
`Sources/COpenCombineHelpers/include/lock_private.h` (from
apple-oss-distributions/libplatform, modified by OpenCombine). It is
licensed OSS, not SDK content; its licence text is in `LICENSES/`.

## Upstream tests

On the pin with Swift 6.0.3 on Linux x86_64: 1575 tests, 1 failure,
`PropertyListDecoderTests.testDecodingFailure` (swift-corelibs-foundation
does not support the openStep plist format). The check skips that one.

## ABI facts

`abi/combine-binds.json` lists the 213 Combine symbols that the 20 E01 apps
importing `Combine.framework` bind (E01 inventory tool rerun from
`worker/E01` `6d25dd9a`; every app's count matches the committed
inventory). Names only, with the demangled form and the binding apps; no
Apple binary was read.

OpenCombine renamed to module `Combine` and built with
`-enable-library-evolution` exports 205 of the 213 with identical mangling.
The 8 misses:

- `Optional.Publisher` and `Result.Publisher` (descriptor, metadata
  accessor, conformance, `Result.publisher` getter): OpenCombine nests them
  as `Optional.OCombine.Publisher` / `Result.OCombine.Publisher`.
- `Publishers.Sequence.first()` returns that nested type.
- `Publisher.encode(encoder:)`: OpenCombine puts `Output: Encodable` on the
  method, Apple on the extension.

This is a Linux ELF approximation; the Mach-O build and the Mac match come
later.

## Stubs

What L16 will provide and this directory stands in for:

- Swift runtime, `libswift_Concurrency`, `libswiftDispatch` and Foundation:
  the host toolchain's Linux libraries (swift-corelibs-libdispatch and
  swift-corelibs-foundation). The probes use `DispatchQueue` through
  `OpenCombineDispatch` (`ProbeShim.probeScheduler`).
- The guest: none yet. The positive case (a Mac-built tool matching the
  Mac) and `T0 UNSUPPORTED` for unimplemented entry points need a guest run
  with L16's overlays; until then the probes run on the host only.

## Not done

- Mac reference trace: `probe/` builds unchanged against Apple's Combine
  (`ProbeShim` picks the module), but no Mac is used here.
- Closing the 8 ABI gaps (un-nesting the Optional/Result publishers),
  a Mach-O `Combine` built for the guest, and trapping unimplemented
  entry points as `T0 UNSUPPORTED`.

## CI row

For `.github/workflows/components.yml` (coordinator adds it):

```yaml
- { name: "U13 frameworks/Combine", run: "frameworks/Combine/check.sh", apt: "swiftlang" }
```
