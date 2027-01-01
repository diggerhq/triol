# runtime/libc-collate — L05-5-1

Darwin `LC_COLLATE` files for `C` and `en_US.UTF-8`, an original loader and
collation engine that reads them, and the evidence that `strcoll`, `wcscoll`
and `strxfrm` order strings as intended. Ticket: `first-wave/next/L05-5-1.md`
(child of L05-5, #313).

```
./check.sh              # fetch (I01) → generate → grade → negative controls; prints RESULT lines and SUMMARY
L0551_CACHE=dir ./check.sh   # reuse downloads
```

Needs `cc`, `python3` and network access to unicode.org and GitHub raw. Nothing
generated is written into the repository.

## Pieces

| Path | What |
|---|---|
| `collate_gen.py` | Generates `C/LC_COLLATE` and `en_US.UTF-8/LC_COLLATE` from the pinned inputs |
| `src/tcollate.[ch]` | Loader (validates every field, named errors) and engine: `tc_strcoll`, `tc_wcscoll`, `tc_strxfrm` with Darwin's semantics |
| `src/tcoll.c`, `src/proto.h` | CLI speaking a line protocol (`c HEX HEX`, `x HEX`) on stdin |
| `host/darwin_harness.c`, `host/shim/` | Builds darling-libc's `collate.c`, `strcoll.c`, `strxfrm.c`, `wcscoll.c` on the host behind the same protocol |
| `uca_oracle.py` | Independent UCA 16.0.0 implementation (NFD, longest and discontiguous contractions, implicit weights) and the graders |
| `vectors/*.json` | Hand-written ordered lists for C and en_US.UTF-8 |
| `mutate.py` | Negative controls: swap two weights, truncate, break the magic |
| `imports/*.json`, `fetch.py` | I01 specs and fetcher for CLDR 46, UCD 16.0.0 and the darling-libc files |

## Format (DARWIN 1.0, little-endian)

`"DARWIN 1.0\n\0"` (12) · version (12, skipped by Darwin) · `collate_info_t`
(144: directive count, 10 directives, chain max len, `pri_count[10]`, flags,
chain count, large count, `subst_count[10]`, `undef_pri[10]`) · char table
256 × `int32[10]` · per-level substitution tables (`int32 val` = `0x40000000|i`,
`int32 str[24]`) · chain table (`int32 str[24]`, `int32 pri[10]`) · large table
(`int32 val`, `int32 pri[10]`). Darwin requires the file size to match the
counts exactly (else `EINVAL`) and the magic (else `EFTYPE`). `C`/`POSIX` never
read a file: Darwin uses byte order and `strxfrm` copies.

## en_US.UTF-8 policy

CLDR 46 root collation (`allkeys_CLDR.txt`, UCA 16.0.0), three forward levels,
variable weighting non-ignorable, no normalization. Weights are renumbered
densely per level from 2 (Darwin's `wcscoll` reads an exhausted string as
weight 1). Expansions go to the substitution tables, contractions (974, up to
3 characters) to the chain table, everything above U+00FF to the large table.
Hangul syllables expand to their jamo. Han, Tangut, Nushu and Khitan get UCA
implicit weights, with the `[lead][trail]` pair stored as one primary;
table entries that spell an implicit out (U+2F00 = U+4E00 + tertiary) map to
the same primary. Unassigned and private-use code points are undefined and
share one primary above everything else.

`C/LC_COLLATE` holds byte order (one directive, weight = byte); it exists so
the loader and vectors can be checked on a file, since Darwin never loads it.

## Evidence (check.sh)

- Hand vectors, 6 for C (31 pairs) and 20 for en_US.UTF-8 (73 pairs): each
  adjacent pair is checked against the oracle (or byte order), then
  `strcoll`, `wcscoll` and the `strcmp` order of `strxfrm` keys must all give
  the written sign, through `tcoll` and through Darwin's own code.
- CLDR 46 `CollationTest_CLDR_NON_IGNORABLE_SHORT.txt`: the oracle orders all
  204,549 rows. On 204,507 adjacent pairs (41 with lone surrogates or NUL
  skipped) the engine agrees with full UCA on 201,359; every disagreement is
  classified and explained by a documented limit (below), none left as
  "other". `strxfrm` and `wcscoll` order all 204,507 pairs exactly like
  `strcoll`. `tcoll` and Darwin's code give byte-identical answers to all
  613,521 requests.
- Negative controls: swapping the primaries of `a` and `b` in the file fails
  exactly the five named vectors in both loaders (three in C); a truncated file
  is rejected (`SIZE_MISMATCH` / Darwin `EINVAL`); a broken magic is rejected
  (`BAD_MAGIC` / `EFTYPE`). Unit tests reject 13 kinds of damage by name.

## Limits (reported, not hidden)

| Class | Pairs | Why |
|---|---|---|
| `not-nfd` | 2,995 | No normalization: Darwin's engine looks up code points as given |
| `unassigned-or-private` | 107 | All undefined code points share one weight (UCA gives each its own FBC0 weight), so different unassigned strings can compare equal |
| `overlapping-contraction` | 38 | Darwin's chain lookup is a binary search that returns any matching contraction, not the longest, when one contraction prefixes another (Tibetan, Kannada, Gurung Khema, …) |
| `discontiguous-contraction` | 8 | No discontiguous matching across non-starters |

- `""` vs an all-ignorable string (U+200B): UCA says equal; Darwin's
  `wcscoll` (and so `strcoll`) puts the empty string first while both
  `strxfrm` keys are empty. Reported as `diverges`; the engine keeps Darwin's
  behaviour.
- Darwin's loader checks only the header and size; `tcoll` additionally
  rejects bad substitution entries, chains, unsorted tables and out-of-range
  weights that Darwin would load (see the unit test output).
- No `POSITION` directive, no `wcsxfrm`, no Mac parity: the table follows the
  policy above, not Apple's shipped `en_US.UTF-8` collation.

## Inputs (pinned, fetched through I01, never committed)

| Import | Revision | Licence |
|---|---|---|
| `cldr-46-uca` (`allkeys_CLDR.txt`, `CollationTest_CLDR_NON_IGNORABLE_SHORT.txt`) | `sha256:ad69ec9b…c94bc` | Unicode-3.0 |
| `ucd-16.0.0` (`UnicodeData.txt`, `PropList.txt`, `Blocks.txt`) | `sha256:63d796a0…9d35a` | Unicode-3.0 |
| `darling-libc-collate` (5 files, host check only) | `e3e74289b2435b4d8367765d21eac1c2a39220ed` | BSD-2-Clause |

Per-file sha256 values are in `imports/*.json`. Generated outputs from these
inputs: `C/LC_COLLATE` `df7b6250…e9db` (10,408 bytes), `en_US.UTF-8/LC_COLLATE`
`bf7bfe33…6030` (8,277,168 bytes); `check.sh` regenerates and compares.
