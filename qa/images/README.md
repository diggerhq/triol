# qa/images — B04 independent check of the v0 image contract

B04 checks the A05 parser (`kernel/image`) and the A04 fixtures (`fixtures/static`) against
judges that share no code with either:

| Judge | What it decides | Where |
|---|---|---|
| stated | hand-written expectation for every envelope, including the full segment map for valid ones | `envelopes.py` |
| model | B04's own reading of `docs/contracts.md` and the v0 input contract, in two separate layers | `model.py` |
| LLVM | an external Mach-O reader (`llvm-objdump --macho`, 19.1.7): well-formedness and the declared segment map | `inspect_llvm.py` |
| A05 | the implementation under test, through its adapter `examples/plan` | `kernel/image` |

## Commands

From the repository root (Linux, tools as in `fixtures/static/README.md`, plus `ld64.lld`):

```sh
qa/images/check.sh                           # adapter + fixtures + dynamic exes, vectors fresh, unit tests, full diff
SEEDS=100 PER_SEED=1000 qa/images/check.sh   # bigger fuzz run
cd qa && python3 -m unittest -v images.test_images   # 11 tests, incl. negative controls (no cargo needed)
cd qa && python3 -m images.mutants           # break A05 38 ways in a scratch copy; each must be caught
cd qa && python3 -m images.envelopes         # regenerate vectors.json (check.sh fails if stale)
```

Build products go to `$OUT` (default `$TMPDIR/tirol-b04`), never into Git. `report.json` there
lists every input with its sha256, the stated verdict and what A05 and LLVM said.

## What is checked

- **Catalogue** (`vectors.json`, 91 envelopes): 14 valid images with complete expected segment
  maps (zero-fill, partial file pages, exactly eight segments, exactly 64 MiB, end exactly 2^47,
  lowest legal VA, entry in the last word, execute-only text, file aliasing, initial below max,
  commands in any order) and 77 invalid ones, one defect each. A05 must reproduce each plan
  exactly and reject each invalid one with an error name allowed for its category
  (`model.CATEGORY_TO_A05`). Categories covered: truncated header, magic (32-bit, swapped, fat),
  CPU and subtype, filetype, flags, reserved word, command count, sizeofcmds past EOF, command
  headers cut by sizeofcmds, cmdsize 0 / 4 / not a multiple of 8 / past sizeofcmds, trailing
  command bytes, eight unsupported commands (LC_MAIN, LC_LOAD_DYLINKER, LC_LOAD_DYLIB, LC_UUID,
  LC_SEGMENT, LC_THREAD, LC_CODE_SIGNATURE, LC_DYLD_CHAINED_FIXUPS), segment shape (sections,
  flags, 80-byte command), file range past EOF or wrapping, alignment of VA, size and file offset,
  overlap after rounding, VA range and wrap, empty segment, file > memory, permission bits, subset
  and W+X, aligned overlaps, nine segments, 64 MiB + 16 KiB, thread missing, duplicated, wrong
  flavor, count or size, and eight entry-point violations.
- **Declaration versus mapping policy.** `model.declaration` judges only well-formedness; LLVM
  judges the same layer independently, and every policy-only rejection must still read as
  well-formed to LLVM. `envelopes.mapping_only` applies the mapping policy alone to the rounded
  declared segments (16 KiB granules, one owner per page, no W+X granule, 2^47, 64 MiB). The
  `round-*` envelopes are disjoint as declared but share a granule once rounded (or would make a
  W+X granule); the contract rejects them earlier via alignment, and the test suite asserts that
  rounding never widens an accepted declaration. For valid images the model also emits the
  page map (file bytes and zero bytes per 16 KiB page).
- **A04 fixtures**: rebuilt from source, digests must match `fixtures/static/vectors.json`;
  A05, the model and LLVM must all give the README layout (one r-x page, pc 0x100000190).
- **Real dynamic executables**: `dynamic/build.sh` links two original assembly files with
  `ld64.lld` (no SDK): `nolib.exe` (LC_MAIN, LC_LOAD_DYLINKER, MH_PIE|MH_DYLDLINK) and
  `dylib.exe` (also LC_LOAD_DYLIB of a self-built dylib, chained fixups). LLVM must read them as
  well-formed; A05 must reject them, and must still reject them after their header flags are
  patched to MH_NOUNDEFS.
- **Fuzz**: seeds 0..N-1 (`random.Random(seed)`), mutations of the valid envelopes (field writes
  with boundary values, bit flips, truncation, appending). Any accept/reject or plan disagreement
  between model and A05, or an A05 crash, fails; each is greedily minimized towards its valid base
  and written with its seed to `$OUT/minimized/`. Different first-failing checks between two
  rejecting judges are counted but are not failures: the contract does not fix check order.
- **Negative controls**: the unit tests run the harness against fake adapters (test
  configuration only) that accept unaligned segments, ignore overlap, misreport a plan, accept
  bad cmdsize or give the wrong error class; each must be reported. `mutants.py` does the same
  against 38 one-line breakages of the real A05 source in a scratch copy.

## Results at base 5e9eb7b (see `evidence/`)

- `check.sh`: 0 failures. Catalogue, A04 fixtures and both dynamic executables agree; A05
  rejects the dynamic ones with `Header` (MH_PIE) and, flags patched, `Commands` (ncmds 13 / 16).
- 100 000 fuzzed inputs (seeds 0..99 × 1000): 0 disagreements, 0 crashes.
- Mutation sweep: 37 of 38 killed; the one survivor (`va < PAGE` → `va < 1`) is equivalent because
  VAs must be 16 KiB-aligned.
- No minimized failures against A05 exist to preserve; the minimizer is exercised by
  `test_negative_fuzz_finds_and_minimizes`.

## Observations for the coordinator

- LLVM 19 does not check load commands against `sizeofcmds`, only against the file
  (`thread-body-truncated`); A05 and the model do. LLVM is stricter than the contract on some
  policy cases (file > memory, duplicate thread, unknown flavor), which are rejected either way.
- The dynamic executables are rejected before their dynamic commands are reached (flags, then
  command count). Each of those commands alone is rejected in the catalogue (`cmd-*`).
- Zero-size segments are rejected (`SEG_EMPTY`). The contract only speaks of zero *file* length;
  B04 treats rejection as the conservative reading.

## Limits

- Host-only. Nothing here maps, loads or runs an image; B05 owns that.
- LLVM is one external reader; no Apple reader or real macOS binary was used.
- The catalogue is hand-stated from the contract text; where the contract is silent (above) the
  stated verdict is B04's reading.
