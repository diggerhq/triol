# P01 offline CI job

A real, small CI job frozen with Mac reference results: configure, build and test
**zlib 1.3.1** (Zlib licence) as a static library with zlib's own test programs.
Two deliberate, original one-line mutations give a known test failure and a known
compile failure. No zlib source is committed; the recipe fetches the release tarball by hash.

**Status: Mac reference captured.** Every variant ran in two sessions on a Limrun macOS VM
with the network denied; all six outcomes met their expectation and the two sessions were
byte-identical, built artifacts included. The VM is a reference host, not bare metal.

| | |
|---|---|
| Source | `zlib-1.3.1.tar.gz` sha256 `9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23`, tag `v1.3.1` = commit `51b7f2abdade71cd9bb0e7a373ef2610ec6f9daf`; extracted tree digest `596c3cdf…` (253 files) |
| Command | `/bin/sh ./configure --static` → `make -j1` → `make -j1 test`, env exactly as in `job.json` (`PATH=/usr/bin:/bin:/usr/sbin:/sbin`, `CC=cc`, `CFLAGS=-O2`, `LC_ALL=C`, `TZ=UTC`, `ZERO_AR_DATE=1`, `SOURCE_DATE_EPOCH=0`, `HOME`=work dir), stdin closed |
| Offline | each stage runs under `sandbox-exec` denying all network (control: curl inside fails with exit 6, outside succeeds) |
| Host | macOS 27.2.1 (26B131), Darwin 27.2.0, VirtualMac2,1, Apple M4 (Virtual), 16 KiB pages, `proc_translated` 0 |
| Tools | Apple clang 21.0.0 (clang-2100.4.1.1), GNU Make 3.81, `/usr/bin/libtool` as archiver (chosen by zlib's configure), SDK 27.2, `/usr/bin/python3` 3.9.6 for the harness |
| Dependency closure | the tarball plus the host tools listed in `job.json` `tools`; links against libSystem only. Nothing is fetched during the job |

## Variants and Mac outcomes (identical in both sessions)

| Variant | Mutation | Outcome |
|---|---|---|
| `pass` | none | all stages exit 0, `*** zlib test OK ***` |
| `fail-test` | `zutil.c`: `zlibVersion()` returns `"0.0.0-tirol-p01"` (tree `7986b5c4…`) | configure, build 0; `make test` exits 2, stdout `*** zlib test FAILED ***`, stderr `incompatible zlib version` |
| `fail-compile` | `#error "tirol-p01-deliberate-compile-failure"` appended to `adler32.c` (tree `1c4683eb…`) | configure 0; `make` exits 2 on `adler32.o`; test not run |

## Artifacts (pass variant)

| Path | sha256 | Bytes | Meaning |
|---|---|---|---|
| `libz.a` | `4e379d0ea75158b65772844f04938170c8a42ed952b85bbd11067d81a609aa63` | 102448 | static archive of the zlib objects |
| `example` | `bbc576a3f39cff3bb2e6db3deb13ede8e4140d8879a6927ff189e14d35562af9` | 124872 | zlib's API test program |
| `minigzip` | `a5828423cb807c1b14fac1c742373a945fbee949e8176f48e285b18c898467d3` | 90856 | zlib's gzip CLI |

Stored on the private Modal Volume `tirol-reference` at `p01/<sha256>`, plus the full capture
tarball `p01/46e56c0312f8165fb4eba1c7f865e654baad41bedafff30027ba77177338ffb2` (261753 bytes).
Semantic probes: `printf 'tirol p01\n' | ./minigzip` gives
`1f8b08000000000000132bc92ccacf51283030e402000f9b48a80a000000` (OS byte `0x13`, Linux gives `0x03`),
and round-trips through `minigzip -d`.

**Allowed variation:** none in outcome: verdict, exit codes, markers, normalized stdout/stderr
hashes, artifact bytes and probe output must match exactly (`workload.py compare`). Excluded:
wall-clock seconds, the host block, and the absolute work dir (rewritten to `$WORK`). Without
`ZERO_AR_DATE=1` `libz.a` carries member mtimes and changes per build (control: `b80cddb4…`);
the executables do not.

**Time limits:** per stage 120 s configure, 300 s build, 120 s test on the reference Mac
(observed about 2.5 s, 0.9 s, 0.35 s). A guest under QEMU TCG needs its own multiplier, not frozen here.

## Commands

```sh
pilot/workload/check.sh             # Linux: verify evidence, 19 tests incl. a host run of all variants twice
pilot/workload/check.sh --offline   # same without fetching zlib (host run skipped)
python3 pilot/workload/workload.py run --variant pass --tarball T --work NEW_DIR --out OUT [--deny-network]
python3 pilot/workload/workload.py compare OUT_A/result.json OUT_B/result.json
```

On the reference Mac: `sh pilot/workload/mac-capture.sh zlib-1.3.1.tar.gz OUT` (log in `evidence/mac/mac.log`).

A Linux run meets the same expectations but is never a reference: its artifacts differ.

## Files

| Path | What |
|---|---|
| `job.json` | The frozen job: source pin, env, stages, timeouts, variants with mutations and expectations, artifacts, probes, Mac reference block, allowed variation. |
| `workload.py` | `host`, `run`, `compare`, `verify`. Standard library only. |
| `test_workload.py` | Tests and negative controls: edited exit (hash and resealed), substituted artifact, Linux host claimed as reference, single session, missing marker, mutable source pin, over-limit stage, timing-only changes ignored, output change detected, pass result against failure expectations, bad mutation anchor, wrong tarball, tar path traversal. |
| `evidence/mac/` | Host facts, capture log, and per session and variant `result.json` plus normalized stdout and stderr. |
