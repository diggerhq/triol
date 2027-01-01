# L05-2 Darwin libc layout and symbol-variant vectors

A machine-readable oracle for L05 (`vectors/layout.json`) and a checker any libc
build can be run against. It covers arm64 Darwin `struct stat` (and `stat64` if
declared), `struct dirent` and `DT_*`, `FILE`/`struct __sFILE` and `struct __sbuf`,
`__stdinp`/`__stdoutp`/`__stderrp`, `fd_set`, `struct tm`, `locale_t` with its
`LC_C_LOCALE`/`LC_GLOBAL_LOCALE` handles and `LC_*` values, and the link names
the headers select (`$DARWIN_EXTSN` per symbol; `$UNIX2003`, `$INODE64` and
`$1050` never on arm64).

```sh
runtime/libc-abi/check.sh      # clang (LLVM 18/19) + Python 3, no SDK, no Mac
```

## How it works

`probe/probe.c` is SDK-free: it computes every fact with `offsetof`/`sizeof`/
constant expressions from whatever headers it is compiled against, and takes
the address of each probed function so the compiler records its link name.

| Step | Command |
|---|---|
| Any host, any headers | `clang --target=arm64-apple-macos11 -nostdinc -isystem HEADERS -S -emit-llvm -O0 -o p.ll probe/probe.c` |
| Record | `python3 -I tools/extract.py ir p.ll --label NAME > observed.json` |
| Grade | `python3 -I tools/check.py observed.json [--exports nm.txt]` |
| Mac capture | `sh tools/mac-capture.sh OUT` on an arm64 Mac (SDK IR, a run with dynamic checks, stat64 and POSIX-mode observations, libSystem exports) |

For L05, point `HEADERS` at the libc build's installed headers and pass
`llvm-nm -gU` output of its dylibs as `--exports`. The checker prints
`FAIL <type>.<field>.<offset|size|signed>: expected X observed Y`, a per-type
`field order differs at ...` line, and exits 1 on any FAIL. `PENDING` (no
established arm64 answer yet) and `NOT-RUN` (dynamic checks that need a run on
the target) never count as a pass.

`ref-include/` is an original minimal model of the headers, written from the
same public facts, so the probe has something to compile against on Linux.
It is test configuration, not a libc; L05 headers must pass on their own.

## Evidence

- Host build (`evidence/host-ref.json`, clang 19.1.7, x86-64 Linux): pass 232,
  fail 0, pending 2 (`popen`, `select`), not-run 6 (dynamic).
- Negative controls (`tests/test_check.py`, 13 tests): swapping `st_uid` and
  `st_gid` in the headers fails exactly `stat.st_uid.offset`, `stat.st_gid.offset`
  and the `stat` order line; also a 32-bit `ino_t`, plain `_fopen`, an `$INODE64`
  name, a swapped `stat64`, swapped `FILE._r/_w`, missing/extra keys, a wrong
  locale handle, a wrong `FD_SET` bit and a missing export.
- Independent cross-check (`evidence/rust-libc-crosscheck.txt`): rust-lang/libc
  0.2.169 for `aarch64-apple-darwin` satisfies 105 compile-time assertions
  generated from the oracle (stat, timespec, dirent, tm, fd_set size, locale_t,
  constants); the same `st_uid`/`st_gid` swap fails by name. Run with
  `tools/rust_crosscheck.py LIBC_SRC OUT` (needs the crate; not in `check.sh`).
- Mac-built evidence already in the repo: jq 1.8.2 arm64 imports (`_fopen$DARWIN_EXTSN`,
  `_fdopen$DARWIN_EXTSN`, `_realpath$DARWIN_EXTSN`, plain `_stat`, `_fstat`,
  `_strftime`, `___stdinp`...) and the C01 probe imports.

## Pending

- **Mac capture**: not run here. Every Mac column is PENDING for the coordinator
  (`tools/mac-capture.sh`).
- `FILE`/`__sFILE` and `__sbuf` offsets rest on public facts only; Rust libc
  treats `FILE` as opaque, so the Mac capture is their first second source.
- `popen` and `select` link names under `_DARWIN_C_SOURCE`; whether `struct stat64`
  is declared on arm64 (expected not); link names under strict POSIX.
