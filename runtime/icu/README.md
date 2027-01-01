# runtime/icu: ICU as libicucore (R04)

[N01-3-2-1](https://github.com/diggerhq/triol/blob/f7c8be0d/first-wave/next/N01-3-2-1.md) claimed on `worker/N01-3-2-1` against R04 daa04e36 and N01-3-2 062acbfd.

Builds ICU4C 78.3 (Unicode 17.0, CLDR 48.2, tz 2026a) the way Apple ships it: one arm64 Mach-O, `/usr/lib/libicucore.A.dylib`, with unversioned C entry points (`uregex_open`, not `uregex_open_78`), plus the data archive `/usr/share/icu/icudt78l.dat`.

```sh
runtime/icu/check.sh      # build, check, probe and negative controls (~2 min on 16 cores)
```

`check.sh` needs Python 3.11+, clang, ld64.lld, llvm-nm, llvm-objdump, libc++ headers matching the clang major version, and a host cc/c++ (Debian trixie: `clang lld llvm libc++-dev g++`). It fetches the pinned tarballs (sha256-checked) into `build/`, which Git ignores. `TIROL_ICU_TARBALL` and `TIROL_ICU79_DATA_ZIP` point at local copies.

## What it builds

| | |
|---|---|
| Source | `icu4c-78.3-sources.tgz`, sha256 `3a2e7a47…e0c0`, pinned in `import/icu.json` (I01 spec format); unmodified |
| Library | `build/root/usr/lib/libicucore.A.dylib`: install name `/usr/lib/libicucore.A.dylib`, compatibility 1, current 78.3, arm64 macOS 14.0 |
| Exports | 1,223 public C entry points (`vectors/exports.json`): every `U_CAPI` function in the common, i18n and io headers that the build defines, plus deprecated `ubrk_safeClone` and 14 Apple-only traps. C++ classes stay hidden |
| Imports | only `/usr/lib/libSystem.B.dylib` (75 symbols) and `/usr/lib/libc++.1.dylib` (16): `vectors/imports.json`, the list L05/L06/L08/C04 must provide |
| Data | `build/root/usr/share/icu/icudt78l.dat`: upstream archive minus `brkitr/cjdict.dict` (IPADIC terms; excluded unless approved) |

Apple conventions followed, from Apple's open-source ICU makefile (tag ICU-76142.5.1.200, ICU 78.1, Unicode 17.0; read for interface facts only): `U_DISABLE_RENAMING=1`, `-fvisibility=hidden`, `-fno-exceptions`, `UCONFIG_NO_MF2=1`, `U_TIMEZONE=timezone`, `U_SHOW_CPLUSPLUS_API`/`U_SHOW_INTERNAL_API`, data in `/usr/share/icu`, tz overrides in `/var/db/timezone/icutz`, libicuio folded in, install name `libicucore.A.dylib` with compatibility version 1. Apple's own current version is 78.1; ours says 78.3 because it is 78.3.

Left out: `io/ustream.cpp` (C++ iostream operators only, needs libc++ localization), ICU plug-ins (`uplug_*`, off by default upstream), Apple's private patches.

## Apple-only entry points

Fourteen C functions are declared in Apple's ICU headers and not in upstream (`vectors/apple-only.json`: `uatimezone_*`, `ualoc_canonicalForm`, `udtitvfmt_*ToResultA`, …). Each is exported as

```
movz x16, #<index in apple-only.json>
brk  #0x5204
```

so a call stops instead of running wrong code. The kernel still has to map `brk #0x5204` to `T0 UNSUPPORTED icu_<index>` (L04 uses `0x4c04`/`0x4c05` the same way); see "Children".

## Checks

| Step | Positive | Negative control |
|---|---|---|
| `tests/test_dat.py` | synthetic archives parse, round-trip and pass | Unicode 18 items, mixed versions, wrong package, denied item, non-archive all fail |
| `tools/dat.py version` | shipped data: package `icudt78l`, Unicode 17.0 in all five property items, no `cjdict` | ICU 79.1 data (Unicode 18.0) rejected, also renamed to `icudt78l.dat`; upstream archive with `cjdict` rejected |
| `tools/dat.py roundtrip` | rewriting the upstream archive reproduces it byte for byte | |
| `tools/macho.py --mutants` | install name, arm64 dylib, deps, no `_78` names, exports = vector, corpus + uregex/ucal/ucol/udat present, traps | 7 mutants (wrong install name, wrong arch, extra dependency, versioned name, extra C++ export, missing `uregex_findNext`, trap replaced by `ret`) each rejected |
| `tools/probe.py link` | `probe/probe.c` as an arm64 Mach-O binds 32 ICU symbols, all to libicucore | |
| `tools/probe.py host` + `grade` | the same ICU sources built for Linux, with the shipped data: 38/38 keys match `vectors/probe-candidate.tsv` | same probe on 79.1 data: 13 failures, grade 5/38 |

## Evidence status

- **Mac reference: blocked (no Mac here).** `vectors/probe-candidate.tsv` is our host output, not the reference. On the reference Mac run `cc -o probe runtime/icu/probe/probe.c -licucore && ./probe > runtime/icu/vectors/probe-mac.tsv`; `check.sh` then grades the host run against it. Expect differences in Apple-patched CLDR data (date formats) and `cjdict` word breaking; `ucal_tzdata` will show the Mac's tz version.
- **Guest run: blocked.** `build/probe-arm64` is ready for `integration/dynamic`, but libicucore imports 75 libSystem and 16 libc++ symbols (malloc, stdio, math, pthread via libc++ mutex, `__cxa_*`); C04's libSystem has five.
- **Reference Unicode version:** Apple's latest published ICU (78.1) is Unicode 17.0, which 78.3 matches. The macOS 27.2.1 profile's own value is unconfirmed until the Mac probe runs (`unicode_version`, `ucol_UCAVersion`, `data_version`).

## Stubs

Test-only stand-ins, replaced when their owners land:

- `stubs/libcxx-site/__config_site` + the host's libc++ headers: stand in for L08's libc++ (`runtime/llvm-rt`, not on main).
- `stubs/darwin-libc/include/`: an original Darwin arm64 C header shim (types, constants, prototypes from public ABI facts; no SDK). Stands in for L05/L06 headers. Values are unverified against a Mac.
- `build/tbd/libSystem.B.tbd`, `build/tbd/libc++.1.tbd`: generated link stubs listing exactly the imports, so the dylib links without an SDK.

## Provenance

`PROVENANCE.json` covers this directory. The ICU source is not committed: `evidence/` holds the I01 pipeline output for `import/icu.json` (NOTICE, per-file SPDX: 1,308 Unicode-3.0, 18 BSD-3-Clause double-conversion) and ICU's LICENSE, the notice the library and data ship with. The I01 run fails only `A11_MUTABLE_REVISION`: `imports.py` requires a bare sha256 for tarballs and writes it as the revision, while A11 accepts only `sha256:<hex>` (`evidence/import-report.json`). Reported to the coordinator rather than edited here.
