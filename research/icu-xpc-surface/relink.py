"""Exercise the pinned strict driver without changing its source or results."""
import json
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
pin, work = map(Path, sys.argv[1:])
res = pin / "results"
sys.path.insert(0, str(pin / "tools"))
import link


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def strict(expected):
    rc, log = link.ld(str(scratch), str(consumer), str(res / "libobjc.tbd"), "strict.out")
    errors = [line for line in log.splitlines() if line.startswith(link.LD_PREFIX)]
    require(rc == 1 and set(link.undefined(log)) == expected and
            all("error: undefined symbol:" in line for line in errors), log)
    return sorted(link.undefined(log))


scratch = work / "link"
consumer = work / "consumer.o"
objs, rows, other, rc, relaxed, _, _ = link.compute(
    str(work / "build.json"), str(work / "work/obj/darling-foundation"),
    str(consumer), str(res), str(scratch), str(here.parent / "v2-demand/matrix.tsv"))
baseline = {row[0] for row in rows}
require(len(objs) == 259 and rc == 1 and not other and not relaxed and len(baseline) == 58
        and baseline == {r["symbol"] for r in link.tbdmod.read_tsv(str(res / "link-undefined.tsv"))},
        "N01-3 baseline drift")
icu, xpc = [here / f"lib{name}.tbd" for name in ("icucore", "xpc")]
exports = link.tbdmod.parse(str(icu)) | link.tbdmod.parse(str(xpc))
removed = baseline & exports
require(len(removed) == 23, "unexpected overlap")
link.FIXTURES.extend([str(xpc), str(icu)])
remaining = strict(baseline - removed)

# The full strict failure set must grow by one, even before isolating the control.
symbol = "_uregex_open"
mutant = scratch / "no-open.tbd"
mutant.write_text(icu.read_text().replace(f"      - '{symbol}'\n", ""))
link.FIXTURES[-1] = str(mutant)
strict(set(remaining) | {symbol})
rc, log = link.ld(str(scratch), str(consumer), str(res / "libobjc.tbd"), "negative.out", remaining)
require(rc == 1 and link.undefined(log) == [symbol], log)
report = dict(v=0, objects=len(objs), baseline=len(baseline), resolved=sorted(removed),
              strict_rc=1, remaining=remaining, negative_delta=link.undefined(log))
(work / "link.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
print(f"strict {len(baseline)} -> {len(remaining)}, negative adds only {symbol}")

# The minimal consumer pulls no XPC references. Force every table entry to
# bind via an arm64 pointer relocation, including the XPC data objects.
expected = {}
for stub in (icu, xpc):
    for row in link.tbdmod.read_tsv(str(stub.with_suffix(".tsv"))):
        expected[row["symbol"]] = "from " + stub.stem
asm = scratch / "all.s"
asm.write_text(".text\n.globl _main\n_main:\n ret\n.data\n" +
               "".join(f".quad {name}\n" for name in expected))
rc, log = link.run(["llvm-mc", "-triple", "arm64-apple-macosx11", "-filetype=obj",
                    str(asm), "-o", str(scratch / "all.o")])
require(rc == 0, log)
rc, log = link.run([link.LD, *link.BASE, "-o", str(scratch / "all.out"),
                    str(scratch / "all.o"), str(icu), str(xpc), str(scratch / "libSystem.tbd")])
require(rc == 0, log)
bindings = link.bindings(str(scratch / "all.out"))
wrong = [name for name, provider in expected.items() if bindings.get(name) != provider]
require(not wrong and len(expected) == 291, f"bad bindings: {wrong}")
print("All 291 names bound to their expected libraries")
