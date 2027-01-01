# E04: API demand across the v2 corpus

Joins the E01 inventories (`research/v2-targets`) into one demand matrix:
every class, C symbol and Swift symbol a corpus app binds at load, how many
of the 34 apps need it, and which v2 ticket owns it. Only symbol names and
counts are recorded; no app bytes, headers or dumps.

## Files

| Path | What |
|---|---|
| `matrix.tsv` | one row per (library, symbol): `apps`, `owner`, `kind`, `lib`, `symbol`, `app_ids`; sorted by demand |
| `ranked/<ticket>.tsv` | the same rows per owning ticket, ranked: what to build first |
| `ranked/unowned.tsv` | symbols no v2 ticket owns (frameworks outside the plan) |
| `ranked/selectors.tsv` | Objective-C selectors referenced, ranked by app count |
| `summary.json` | totals, per-app counts, per-owner counts, `matrix_sha256` |
| `owners.json` | ordered rules mapping (library glob, optional name regex) to a ticket |
| `tools/demand.py` | builds everything above from E01 detail files |
| `tools/recount.py` | positive control: independent recount with `llvm-objdump --dyld-info` |
| `tools/control.py` | negative control: drop each app, check exactly its counts move |

Imports E01 resolved as `embedded` (the app's own frameworks) are not
demand and are skipped; `system`, `missing-weak` and `special` imports count.

## Regenerate

When the corpus changes, regenerate E01 detail and rebuild:

```sh
cd research/v2-targets
python3 -I tools/acquire.py
python3 -I tools/inventory.py --out /tmp/detail
cd ../v2-demand
python3 -I tools/demand.py --e01 ../v2-targets --detail /tmp/detail
```

`demand.py --check` fails with `DRIFT` when the committed outputs differ,
and with `DETAIL_HASH` when a detail file does not match the
`detail_sha256` E01 committed.

## Check

`./check.sh` runs the unit tests, regenerates E01 detail from the pinned
archives (about 580 MB download, cached), then the drift check, the
positive recount, the negative control, and a recount that must fail.
`./check.sh --offline` runs the unit tests only. Needs `llvm-nm`,
`llvm-objdump` (LLVM 19), `7zz`, `tar`, `bzip2`.

## Findings

- 507 app-symbol cells in E01's imports are undefined in the symbol table
  but never bound by dyld (for example `__swift_FORCE_LOAD_$_*`). The
  recount reports them separately; they are still in the matrix.
- 903 symbols have no owning ticket (AppIntents, FoundationModels, Charts,
  StoreKit, CloudKit, WidgetKit, OpenGL and others): see `ranked/unowned.tsv`.
