# L05-3 · Darwin stdio behaviour vectors

A host-runnable oracle for L05's stdio slice: `vectors.tsv` (111 rows) and
an original C runner, `runner.c`. Each row is tagged `iso`, `posix` or
`darwin` and cites its public source. L05 later builds the same runner
against its Darling libsystem_c in the guest (`-DTIROL_DARWIN`). Until L02
lands, the darwin rows libbsd implements run against libbsd on the host.

```sh
runtime/libc-stdio/check.sh        # from the repository root
```

You need clang, musl-gcc, libbsd (with pkg-config) and python3. On Debian
or Ubuntu, install `clang musl-tools libbsd-dev pkg-config python3`. The
check builds three runners (glibc with clang, musl with musl-gcc,
glibc+libbsd) and two LD_PRELOAD negative shims. It writes JSONL reports
to `$OUT` (default: a temp dir) and prints `L05-3 PASS` or `L05-3 FAIL`.

## Coverage

- **printf family:** snprintf/vsnprintf/sprintf return values under
  truncation (including `NULL, 0`), `%n`, `%ls` (width, precision),
  `%e`/`%f` correct rounding and ties-to-even, `%g` style selection, `%a`
  exactness (round trip), inf, flags, and POSIX positional `%n$`/`*m$`.
- **scanf:** EOF versus matching failure, `%n`, `%i` bases, widths, scansets,
  `%c` white space, `%*`, hex and inf strtod input, and positional args.
- **FILE buffering:** setvbuf full, line and unbuffered (observed through a
  pipe), invalid mode; ungetc reads, fseek/SEEK_CUR discard, ftell, EOF
  arguments, EOF clearing; fflush on a seekable input stream (offset sync,
  pushback discarded); sticky EOF and clearerr; error indicator on a
  read-only stream; fmemopen read and NUL on close; open_memstream.
- **darwin:** `%a` form (leading 1, zero as `0x0p+0`); long double is
  binary64 (`sizeof` 8, 53-bit mantissa, `%Lg`, `%La`); asprintf; fgetln;
  funopen read, write and missing writefn; fpurge of output and after ungetc.

## Vector format

Tab-separated: `id tag needs op a1 a2 a3 expect source`. `needs` lists the
capabilities a darwin row requires. Those are `darwin-printf`, `darwin-abi`,
`asprintf`, `fgetln`, `funopen` and `fpurge`. The fields `a1` to `a3` accept
the escapes `\\`, `\t`, `\n` and `\xHH`, and `-` means empty. Each op writes a
transcript that is compared byte for byte with `expect`, escaped the same
way. For printf ops it is `ret:written[;n=K]`. For sscanf it is
`ret:v1,v2,...`, where unassigned targets keep the sentinel -99 and
floating values appear as IEEE bits. Procedural ops list what they observed
in order, and a character of -1 is EOF.

A row runs when its `needs` are met. Otherwise a darwin row is a skip, and
an iso or posix row is a fail. The runner writes one JSON line per row:
`id`, `tag`, `status` (pass, fail, skip or error), `source`, and `got` and
`expect` on failure. A summary line comes last. The exit status is non-zero
on any fail or error. The runner reports through `write(2)` and its own
formatting, never through stdio. A broken libc can fail rows, but it cannot
corrupt the report.

## Negative controls

- `neg/shim_snprintf.c` makes snprintf return the truncated length. It must
  fail exactly `pf.trunc`, `pf.trunc.size1`, `pf.trunc.null0`,
  `pf.trunc.short1` and `pf.trunc.multi`, with a non-zero exit.
- `neg/shim_ungetc.c` pushes the last ungetc byte back after every fseek. It
  must fail exactly `ungetc.fseek` and `ungetc.fseek.cur`.

## Host reference bugs

`host-divergences.tsv` lists known reference-library bugs. `check.sh`
reports a listed row as `xfail` only on a matching libc, using the glibc
version the runner records about itself. Any other failure still fails the
check. There is currently one entry: `fflush.input.ungetc` fails on glibc
before 2.42 ([bug 5994](https://sourceware.org/bugzilla/show_bug.cgi?id=5994)).
Debian trixie (2.41) hits it. glibc 2.44 passes.

## Known limits

- None of the darwin rows has been observed on a Mac. They come from public
  man pages and Apple's ABI document. The gnulib manual reports that macOS 14
  does not discard ungetc pushback on fflush. If so, Darwin fails the posix
  row `fflush.input.ungetc`, and it needs a darwin row from a Mac capture.
  This ticket does not guess one.
- `spec/arm64` (A02) has no long-double fact yet, despite the ticket's
  reference. The `darwin-abi` rows cite Apple's public ARM64 document instead.
- glibc writes through when a setvbuf buffer is under 128 bytes. ISO
  permits this ("intended", 7.21.3p3), so the buffering rows use 1 KiB.
