# N01-1 GNUstep target config for arm64-apple-macosx

Generates the configure outputs libs-base and libs-gui need (libs-base
`config.h` and `GSConfig.h`, libs-gui `config.h` and `GSVersion.h`) for
`arm64-apple-macosx11` without running target code, then compiles every
libs-base and libs-gui translation unit against them the way N01 measured.

## Result

Per-TU compile, thin arm64 `MH_OBJECT` required (`results/summary.json`,
rows in `results/build-files.tsv`), clang 21.1.8:

| candidate | N01 baseline (no config headers) | with generated headers |
|---|---|---|
| gnustep-base | 3 / 280 | **214 / 280** |
| gnustep-gui | 0 / 329 | **312 / 329** |

Required TUs: `NSString.m` **ok**; `NSObject.m`, `NSArray.m`,
`NSDictionary.m` **fail**. The positive gate (all four) is therefore **not met**.

The remaining failures are not configure questions. libs-base's
`NeXT_RUNTIME` path does not match the objc4-951.7 headers on arm64:

- objc4 `objc-api.h:122` forces `OBJC_OLD_DISPATCH_PROTOTYPES 0` on arm64,
  so `IMP` is `void (*)(void)`; libs-base calls IMPs uncast
  (`NSArray.m:451`, `NSDictionary.m:187`, 29 TUs with "too many arguments").
  On arm64 Darwin a variadic call is also a different calling convention, so
  this is a real ABI issue, not a warning to silence.
- `NSObject.m` includes `objc/Protocol.h`, which brings objc4's
  `@interface NSObject` beside GNUstep's (5 TUs), and calls the GNU runtime's
  `objc_msg_lookup`.
- 12 TUs include GNU-runtime-only `objc/encoding.h` unconditionally.
- Optional libraries absent from the open SDK headers: curl, avahi, tiff,
  libavcodec, dns_sd, ffcall (`avcall.h`), plus Windows-only files.

Repro (after `reproduce.sh` or with any scratch dir that has the inputs):
`grep -E 'NS(Object|Array|Dictionary)\.m' results/build-files.tsv`.

## How answers are made

`answers.json` answers every question the four templates ask (507 in total;
`gen.py` fails on a missing or unasked answer). Each answer is one of:

- `a02`: from `spec/arm64/facts.json` (byte order; pointer width from
  `image.cputype` ABI64 bit + `MH_MAGIC_64`; LP64 long width).
- a compile-only probe (`const`, `header`, `decl`, `member`, `type`) run with
  `clang -target arm64-apple-macosx11 -nostdinc -fsyntax-only` over the Darling
  open SDK headers and objc4 public headers. Constants are read from a
  deliberately failing `_Static_assert` diagnostic. Each probe has a recorded
  `expect`; a different result fails the run. `sizeof(void *)` and
  `sizeof(long)` probes are also checked against A02.
- `set` with a `src` citation: `cfg` (configure.ac logic), `crosscfg`
  (libs-base `cross.config`, upstream's defaults for run tests when cross
  compiling), `apple-arm64` (Apple's arm64 ABI notes) or `policy` (a choice
  for this measurement).

`cflags` holds the two compiler defines configure would put in OBJCFLAGS:
`NeXT_RUNTIME=1` (configure.ac:1372, apple runtime) and
`OS_OBJECT_USE_OBJC=0` (Darling `os/object.h:50` opt-out; otherwise
`dispatch.h` declares a second `NSObject`). `results/answers.tsv` lists every
answer with its value, basis and source.

## Commands

```sh
./check.sh          # offline, CI: table hygiene, static asserts, results consistency, tests
./reproduce.sh      # fetch pins, gen.py, static-assert GSConfig.h, compile all TUs, compare
GSC_SCRATCH=/tmp/gsc ./reproduce.sh     # reuse a fetched scratch dir
python3 -I tools/check.py gsconfig /tmp/gsc/out/GNUstepBase/GSConfig.h
```

`check.py gsconfig` rejects a `GSConfig.h` whose `GS_SIZEOF_VOIDP`,
`GS_SIZEOF_LONG` or `GS_WORDS_BIGENDIAN` disagree with A02, or any
`GS_SIZEOF_*` that disagrees with clang's size for the target.
`check.py compare` rejects results not byte-identical to a fresh run, so a
hand-edited count or row fails `reproduce.sh` even when it is internally
consistent (`check.sh` already rejects counts that disagree with the rows).

## Unknowns and limits

- Objective-C runtime headers are objc4-951.7 public headers, the R01
  stand-in N01 used. A real R01 may change the runtime results above.
- Link tests (`AC_CHECK_FUNCS`) are answered by declarations in the open SDK
  headers; nothing is linked. Run tests come from `cross.config` or are
  inverted where it assumes the GNU runtime (`HAVE_LOAD_METHOD`,
  `HAVE_INITIALIZE`).
- libxml2 is probed false: its headers sit under `usr/include/libxml2`, which
  N01's include path omits. ICU and libdispatch probe true; GnuTLS and
  NSURLSession (curl) are off by policy.
- `PTHREAD_GETNAME`/`PTHREAD_SETNAME` forms are left undefined; the Darwin
  one-argument `pthread_setname_np` is not one of configure's forms.
- `first_error` text depends on the clang version; `reproduce.sh` compares
  byte for byte, so use clang 21.1.8.
- Generated headers are not committed (filled-in LGPL templates); they are
  rebuilt in scratch by `gen.py` in about 3 s.
