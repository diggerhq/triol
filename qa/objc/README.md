# R05 — Objective-C runtime conformance suite

Black-box tests for the Objective-C runtime API and metadata features ranked by E04
(`research/v2-demand/ranked/R01.tsv`, 110 libobjc symbols). Written against the public
runtime interface only, independently of R01's sources. No Apple code or headers: the
suite declares what it uses in `include/tobjc.h`.

## Layout

| Path | What |
|---|---|
| `tests/*.m` | 42 tests (`TEST(name)`), `arc_*.m` built with `-fobjc-arc` |
| `expected/<test>.txt` | exact stdout of each test, from documented semantics; Mac capture pending |
| `include/tobjc.h` | the suite's own runtime declarations |
| `host/` | host harness: freestanding aarch64-linux loader run under `qemu-aarch64` |
| `tools/suite.py` | build / run / coverage / compare |
| `tools/plant.py`, `tools/negative.py` | planted method-cache bug and its grading |
| `profiles/host-r01.tsv` | per-test status of R01 on the host harness |
| `mac/` | reference capture on an Apple-silicon Mac |
| `check.sh` | the gate |

## Commands

```sh
qa/objc/check.sh                     # coverage, R01 vs profile, negative control
python3 -I qa/objc/tools/suite.py build --out OUT
python3 -I qa/objc/tools/suite.py run --out OUT --libobjc libobjc.A.dylib --label x [--only t1,t2]
qa/objc/mac/run.sh                   # on a Mac: captured/<test>.txt + diff vs expected/
```

Every test runs in its own process. `PASS` = stdout equals `expected/`; `FAIL` = it differs
(diff in `results/<label>/<test>.diff`); `UNSUPPORTED` = the run reached
`T0 UNSUPPORTED 1 <entry point>`; `FAULT` = `T0 FAULT 1 SIGSEGV|ABORT`.

## Host harness

`host/objchost` maps `libobjc.A.dylib` and the test image (both arm64 Mach-O), binds
chained fixups, and plays dyld: it registers the images with `_dyld_objc_register_callbacks`
in dyld's order (map both, then `load_images` for libobjc, then for the tests after
`_objc_init`). Any import it does not provide binds to a trap that prints
`T0 UNSUPPORTED 1 host_<symbol>` and exits.

## Findings against R01 (worker/R01 8f592f5)

1. **Every `objc_retain`/`objc_release` faults.** `retain-release-helpers-arm64.s` masks the
   isa with `ISA_MASK_NOSIG` = `0x00007ffffffffff8` (`isa.h:102`, the `TARGET_OS_OSX`
   value), but arm64 (non-arm64e) objects use `ISA_MASK` `0x0000000ffffffff8` with the
   magic bits at 36+. With `isa.h:102` set to `0x0000000ffffffff8ULL` all 10 affected tests
   pass. Minimal repro: `suite.py run ... --only retain_release`.
2. **`imp_implementationWithBlock` aborts**: `couldn't dlopen libobjc-trampolines.dylib`.
   R01 links the trampolines into libobjc.A.dylib but the upstream code still dlopens
   `/usr/lib/libobjc-trampolines.dylib`. Test `block_imps`.

## Stubs

- Harness stand-ins for unmerged lanes: dyld image registration (L02), `os_unfair_lock`
  and pthread TLS (L06), Mach/`task_*` (L07), blocks runtime `_Block_copy/_release` (L09),
  and the libc/malloc subset libobjc needs. Not the real implementations.
- Text rewrites at load: `mrs TPIDRRO_EL0` → `TPIDR_EL0`, `svc #0x80` → `brk`.
- `dlopen` always fails; libc++abi/libunwind (`__cxa_*`, `_Unwind_*`, `std::terminate`),
  `pthread_create` and `swift_*` are unprovided, so the 4 exception tests are `UNSUPPORTED`.
- R01 is not on main: `check.sh` takes `$R01_SRC`, else `runtime/objc` in the tree, else
  fetches `origin/worker/R01`.
- `expected/` is written from documented behaviour, not yet captured on a Mac.
- Guest run blocked until R01's dependencies (L02/L06/L07/L09, libc++abi, libunwind) land.

## Provenance

All tests are original. objc4 (APSL) and GNUstep libobjc2 tests were consulted for facts
only; nothing is copied, so no third-party licence applies here.
