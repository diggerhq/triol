# UAX #14 line breaking from the UCD (U04-2-1)

Line-break classes generated from the Unicode Character Database 15.1.0 and
the full UAX #14 revision 51 rule set (LB2–LB31, including the 15.1 rules
LB15a, LB15b and LB28a), behind the break-opportunity interface U04-2's
typesetting core calls. C11, no allocation, no dependencies.

| Path | Role |
| --- | --- |
| `import/ucd-15.1.0.json` | I01 spec: `UCD.zip` pinned by sha256, the five files used, Unicode-3.0 licence text pinned |
| `import/fetch.py` | Fetch shim for I01 (see Stubs): verify zip, stage subset, run `imports.py import --source` |
| `third_party/ucd/` | I01 output: `LineBreak.txt`, `auxiliary/LineBreakTest.txt`, `EastAsianWidth.txt`, `extracted/DerivedGeneralCategory.txt`, `emoji/emoji-data.txt`, licence, `NOTICE`, `SPDX.json` (the lock), `PROVENANCE.json` |
| `gen/gen_table.py` | Checks the inputs against the lock, resolves LB1, writes `lb_table.c` |
| `lb_table.c` | Generated two-stage table, one byte per code point (class + aux bit for East Asian width, Pi/Pf or Extended_Pictographic∩Cn); 42 KiB of data |
| `lb.h`, `lb.c` | Classes, `lb_breaks32`, `lb_breaks16`, `lb_breaks16_cb` |
| `adapter/ts_linebreak.c` | U04-2's `ts_break_class` / `ts_breaks` (`typesetting.h`) on top of `lb.c`; replaces its `linebreak.c` |
| `tests/conformance.c` | Runs every line of `LineBreakTest.txt` (UTF-32 and UTF-16) |
| `check.sh` | Everything below |

## Run

```sh
frameworks/AppKit/linebreak-ucd/check.sh              # offline
frameworks/AppKit/linebreak-ucd/check.sh --online     # also re-imports UCD.zip, requires the same tree
CFLAGS='-O1 -fsanitize=address,undefined -fno-sanitize-recover=all' frameworks/AppKit/linebreak-ucd/check.sh
python3 frameworks/AppKit/linebreak-ucd/import/fetch.py   # re-import (writes third_party/ucd)
python3 frameworks/AppKit/linebreak-ucd/gen/gen_table.py  # regenerate lb_table.c
```

`check.sh` verifies the import with I01 (tree sha256 `c30b0717…`), regenerates
`lb_table.c` and requires it byte-identical, requires
`RESULT PASS 10274/10274` on `LineBreakTest-15.1.0.txt`, then runs the
negative controls: dropping LB25, LB30a or LB28a, or mis-classing U+0028 or
U+1F1E6 as AL, must fail named test lines; dropping each of the 34 rules must
fail some line; a `LineBreak.txt` edited after import must be refused by the
generator (`LOCK_MISMATCH`). Last it builds the merged U04-2 core
with `adapter/ts_linebreak.c` in place of its `linebreak.c` and runs its
vectors and fuzz with the Unicode 15.1 expectation below.

## Model

- LB1 is resolved when the table is generated (AI, SG, XX → AL; SA → CM for
  Mn/Mc, else AL; CJ → NS); `@missing` defaults apply first.
- Text is read as clusters (LB9/LB10); each boundary runs the rules in order
  with O(1) state about earlier clusters and one cluster of look-ahead
  (LB15b, LB25, LB28a).
- LB13 and LB25 use the number tailoring of UAX #14 §8.2 Example 7, which
  `LineBreakTest.txt` states it uses. Untailored LB25 is not offered.
- U+25CC DOTTED CIRCLE is the ◌ of LB28a. U04-2's older class enum has no
  AK/AP/AS/VI/VF: the adapter reports them as AL/AL/AL/CM/CM (Example 8), the
  rules still see the real class.

## Unicode 15.1 vector

[UAX #14 revision 51](https://www.unicode.org/reports/tr14/tr14-51.html#LB15a)
replaced LB15 with LB15a and LB15b. U+0022 is neither initial nor final
punctuation, so LB18 allows a break after the space. The pinned
[LineBreakTest.txt line 6202](third_party/ucd/auxiliary/LineBreakTest.txt#L6202)
requires `0022 × 0020 ÷ 0028`.

The merged core's Unicode 15.0 suite serves as a negative control. It must
fail only at scalar 2 of `LB15-qu-sp-op`. For the positive run,
[the 15.1 vector](tests/linebreak-15.1.txt) replaces that row in a temporary
copy. All 56 linebreak cases, 19 layout cases and 3,000 fuzz edits must pass.

## Stubs

- I01 cannot fetch `UCD.zip`: its `tarball` path runs GNU `tar`, which does
  not read zip. `import/fetch.py` does the fetch step only (sha256 check,
  subset) and hands the tree to `imports.py import --source`; scanning,
  licences, lock and A11 sidecar are I01's.
- I01 writes a tarball `revision` unchanged, but A11 accepts only
  `sha256:<hex>`, while I01's own fetch wants bare hex. The spec uses
  `sha256:<hex>`, which only `fetch.py` can verify.
