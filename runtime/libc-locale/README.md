# runtime/libc-locale — Darwin locale files for C and en_US.UTF-8 (L05-5)

Original generator and reader for the on-disk locale formats Darwin's libc
loads from `/usr/share/locale/<name>/LC_*`. No locale data is committed: the
files are generated from pinned inputs at check time.

```sh
runtime/libc-locale/check.sh            # everything below, ~40 s; prints RESULT lines and SUMMARY
python3 -I runtime/libc-locale/test_locale.py   # unit tests only, no network
```

| File | Role |
|---|---|
| `fetch.py CACHE` | Downloads the pinned inputs, checks sha256, imports them through I01 (`policy/imports`) |
| `locale_gen.py --ucd DIR --out DIR [--format A\|B] [--drop-case U+XXXX]` | Writes `C/` and `en_US.UTF-8/` `LC_CTYPE`, `LC_NUMERIC`, `LC_MONETARY`, `LC_TIME`, `LC_MESSAGES` |
| `locale_read.py FILE...` / `--dump LC_CTYPE OUT` | Validating reader; dump = (runetype, towlower, towupper, wcwidth) for 0..0x10FFFF |
| `ucd_oracle.py` | Expected answers derived from the UCD (separate code from the generator) and POSIX; compares dumps |
| `host/harness.c`, `host/shim/` | Host build of the Darwin-carried FreeBSD rune loader (`_Read_RuneMagi`, fetched, not committed) writing the same dump |
| `mutate.py` | Makes bad-magic and overlapping-range copies for the negative controls |
| `vectors/text.json` | Hand-written expected values for the text categories |
| `imports/*.json` | I01 specs: UCD 16.0.0, darling-libc `e3e74289` loader files |

## Format facts (read from darling-libc `e3e74289`, not copied)

- **LC_CTYPE** (`locale/FreeBSD/runefile.h`, `rune.c`). The loader accepts
  `RuneMagA` (big-endian, with 32-bit placeholder slots where the in-memory
  struct has pointers; 16-byte range entries) and `RuneMagB` (native-endian,
  no placeholders; 12-byte entries). Anything else fails with `EFTYPE`. The
  ticket's "RuneMagi" is the in-memory magic, never on disk; upstream FreeBSD
  reads `RuneMag1`, a different layout. We write A by default (B with
  `--format B`). Layout: magic[8], encoding[32], invalid rune, runetype /
  maplower / mapupper for 0..255, range counts, ranges, then per-code-point
  type arrays for runetype ranges with map 0.
- **Class bits** (`include/_ctype.h`): A 0x100, C 0x200, D 0x400, G 0x800,
  L 0x1000, P 0x2000, S 0x4000, U 0x8000, X 0x10000, B 0x20000, R 0x40000,
  I 0x80000; width in bits 30..31 (SW0..SW3), hex value in the low byte.
  `wcwidth`: 0 for NUL; the width bits if set; else 1 if printable, -1 if not.
- **Text categories** (`ldpart.c`, `lnumeric.c`, `lmonetary.c`, `timelocal.c`,
  `lmessages.c`): one value per LF-terminated line; LC_NUMERIC 3 lines,
  LC_MONETARY 15–21, LC_TIME exactly 58, LC_MESSAGES 2–4. `-1` in a grouping
  or numeric monetary field means CHAR_MAX.
- Darwin never loads files for `C`/`POSIX` (the table is built in); the `C/`
  files here mirror POSIX so a reader or a test can compare them.

## en_US.UTF-8 class policy (UCD 16.0.0)

Unassigned (Cn) and surrogates (Cs): no class, identity case, width -1.
cntrl = Cc, Zl, Zp. space = White_Space minus U+00A0, U+2007, U+202F; blank =
space and (Zs or tab). graph = not Cc/Zs/Zl/Zp; print = graph or Zs. upper /
lower = the Uppercase / Lowercase properties. digit and xdigit = ASCII only.
alpha = Alphabetic, non-ASCII Nd, upper or lower. punct = graph and not alpha
or digit. ideogram = Ideographic. Case maps: UnicodeData simple mappings.
Width 0 for Mn, Me, Cf (except U+00AD), U+1160..U+11FF, U+200B; 2 for East
Asian Width W/F; otherwise 1 for printable. T and Q are never set.

This is a stated policy, not a capture of what macOS answers: see Stubs.

## Stubs

- LC_COLLATE is not generated (proposed child L05-5-1). On Darwin a missing
  LC_COLLATE makes `setlocale(LC_ALL, "en_US.UTF-8")` fail; single categories
  load.
- No Mac comparison: en_US.UTF-8 classes and widths follow the policy above,
  not a capture from macOS.
- Upstream `rune.c` trusts range order. The host harness checks the decoded
  runetype, maplower and mapupper tables before lookups in both dump and
  `--walk` modes. Each table has a one-code-point overlap control. Acceptance
  or a missing table-specific rejection fails `check.sh`.
