# U10-4-2-1 · Symbol names through wrappers

The second pass over 34 E01 apps adds 31 site/name pairs in six apps.
Of 27 distinct names, nine are new to the corpus. The other 18 were
already known in a different app. The parent tables stay read-only.

* `names-wrappers.tsv` excludes names already recorded for the same app
  in U10-4-2's `names.tsv`. Each row gives the whole Mach-O file's SHA-256,
  then unslid arm64 call VAs from the API out to its caller(s). Picker
  evidence gives the lookup call VA and pointer slot VA.
* `dynamic.tsv` freezes the 49 missing-name sites behind iTerm2's
  `apps.tsv` count. 46 use x2, three call Swift thunks with a register
  pair starting at the indicated register. `baseline.py` uses CPython
  line monitoring to check this vector against the final upstream sweep.
  The vector only drives the accounting report. The name pass discovers
  sites independently.
* `iterm2.tsv` accounts for all 49 including names already in the parent.
  17 resolve through the bounded lookup, one to both safari and safari.fill.
  Of the rest, 27 depend on unmodeled call results, four on untracked
  registers and one on a nonliteral argument. An @ address in a reason
  locates the producer or move, sometimes in a caller of the wrapper.

## Reproduction

Use Linux, Python 3.12+, curl, full 7-Zip, tar and bzip2. Before #363
lands, from the repository root, point SYMBOL_DEMAND at its read-only tree.

```sh
git fetch origin refs/pull/363/head
pin=$(mktemp -d)
git archive 5318f77b322f13eae252fb4b5983960a74a5df0c research/symbol-demand | tar -xC "$pin"
export SYMBOL_DEMAND="$pin/research/symbol-demand"
cd research/symbol-demand/wrappers
./check.sh --offline
python3 -IB baseline.py
./check.sh
```

With the prerequisite present, omit the pin setup. The full run uses E01's
hash-checked archives in TIROL_V2_CACHE (default outside Git). Run
`python3 -IB scan.py` to regenerate both derived tables. The check compares
bytes and verifies the parent scanner and tables before and after.
U10-4 #328 at 41d5830e72 supplies context for consumers of the names.

## Scope

The pass indexes BL targets, selector stubs and objc_msgSend via x1
selector references. Only unique implementations in compact relative
method lists are followed. A selector match is a static candidate, since
the receiver class and runtime overrides are unknown. Argument replay
covers up to 128 instructions, stops propagation at unconditional branches
and returns, and follows up to four wrapper edges. Cycles and deeper chains
are unresolved. This linear model misses control-flow joins, spills,
arbitrary bridges and computed names. A conditional select needs both
constants. Two independently selected Swift words are ambiguous.

The picker recognizer checks the shift, unsigned bound, nil exit and scaled
load. The bound gives 9,184 entries in iTerm2 3.7.11. Only in-range constant
indexes that reach a watched API count. An unreferenced table entry alone
provides no call-site evidence. Fixtures encode synthetic arm64 instructions
in memory. No app code, artwork or SDK files are distributed.
