#!/bin/sh
# L05-3 stdio behaviour vectors: host check.
# Builds runner.c against glibc (clang), musl (musl-gcc) and glibc+libbsd,
# runs vectors.tsv, then runs two LD_PRELOAD negative controls.
# Env: CC (clang), MUSL_CC (musl-gcc), LIBBSD_CFLAGS / LIBBSD_LIBS
# (default: pkg-config libbsd), OUT (reports; default a temp dir).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
CC=${CC:-clang}
MUSL_CC=${MUSL_CC:-musl-gcc}
OUT=${OUT:-$(mktemp -d "${TMPDIR:-/tmp}/l053.XXXXXX")}
mkdir -p "$OUT"
LIBBSD_CFLAGS=${LIBBSD_CFLAGS-$(pkg-config --cflags libbsd 2>/dev/null || true)}
LIBBSD_LIBS=${LIBBSD_LIBS-$(pkg-config --libs libbsd 2>/dev/null || echo -lbsd)}
# No fortify (it would route snprintf to __snprintf_chk), no builtins
# (calls must reach the library under test).
CF="-std=c11 -O1 -fno-builtin -U_FORTIFY_SOURCE -Wall -Wextra -Wno-deprecated-declarations"
V="$here/vectors.tsv"
fail=0

$CC $CF -DRUNNER_LABEL='"glibc"' "$here/runner.c" -o "$OUT/run-glibc" -lm
$MUSL_CC $CF -DRUNNER_LABEL='"musl"' "$here/runner.c" -o "$OUT/run-musl" -lm
# shellcheck disable=SC2086
$CC $CF -DHAVE_LIBBSD -DRUNNER_LABEL='"glibc+libbsd"' $LIBBSD_CFLAGS "$here/runner.c" \
    -o "$OUT/run-libbsd" $LIBBSD_LIBS -lm 2>&1 | grep -v 'fgetln' >&2 || true
[ -x "$OUT/run-libbsd" ] || { echo "FAIL libbsd build"; exit 1; }
$CC -shared -fPIC -O1 -U_FORTIFY_SOURCE "$here/neg/shim_snprintf.c" -o "$OUT/shim_snprintf.so"
$CC -shared -fPIC -O1 -U_FORTIFY_SOURCE "$here/neg/shim_ungetc.c" -o "$OUT/shim_ungetc.so" -ldl

run() { # name, then command; report to $OUT/name.jsonl, exit code to $OUT/name.rc
    n=$1; shift
    set +e; "$@" "$V" > "$OUT/$n.jsonl"; echo $? > "$OUT/$n.rc"; set -e
}
run glibc "$OUT/run-glibc"
run musl "$OUT/run-musl"
run libbsd "$OUT/run-libbsd"
run neg-snprintf env LD_PRELOAD="$OUT/shim_snprintf.so" "$OUT/run-glibc"
run neg-ungetc env LD_PRELOAD="$OUT/shim_ungetc.so" "$OUT/run-glibc"

python3 -I - "$OUT" "$V" "$here/host-divergences.tsv" <<'PY' || fail=1
import json, sys
out, vec, divf = sys.argv[1:4]
def ver(v): return tuple(int(x) for x in v.split(".")[:2]) if v else (999,)
divs = [l.rstrip("\n").split("\t") for l in open(divf) if l.strip() and not l.startswith("#")]
def xfails(n):
    """Rows allowed to fail on run n: listed bugs of the libc it ran on."""
    head = json.loads(open("%s/%s.jsonl" % (out, n)).readline())
    g = head.get("glibc")
    print("run %s: %s" % (n, "glibc " + g if g else head["label"]))
    return {i: ref for i, lib, below, ref in divs if lib == "glibc" and g and ver(g) < ver(below)}
xfail = {n: xfails(n) for n in ("glibc", "musl", "libbsd", "neg-snprintf", "neg-ungetc")}
rows = [l.split("\t") for l in open(vec) if l.strip() and not l.startswith("#")]
tags = {r[0]: r[1] for r in rows}
assert len(tags) == len(rows), "duplicate row id"
for r in rows:
    assert len(r) == 9 and r[8].strip(), "row without source: %s" % r[0]
def load(n):
    recs = [json.loads(l) for l in open("%s/%s.jsonl" % (out, n))]
    res = {r["id"]: r for r in recs if "id" in r}
    summ = recs[-1]["summary"]
    return res, summ, int(open("%s/%s.rc" % (out, n)).read())
ok = True
def want(cond, msg):
    global ok
    print(("ok   " if cond else "FAIL ") + msg)
    ok = ok and cond
BSD = {"fgetln", "funopen", "fpurge"}
for n in ("glibc", "musl", "libbsd"):
    res, summ, rc = load(n)
    want(set(res) == set(tags), "%s: every row reported" % n)
    xf = {i for i, r in res.items() if r["status"] == "fail" and i in xfail.get(n, {})}
    for i in sorted(xf):
        print("xfail %s: %s (%s)" % (n, i, xfail[n][i]))
    bad = [i for i, r in res.items() if r["tag"] != "darwin" and r["status"] != "pass" and i not in xf]
    want(not bad, "%s: every iso/posix row passes (xfail aside) %s" % (n, bad or ""))
    if n == "libbsd":
        need = [r[0] for r in rows if r[1] == "darwin" and r[2] != "-" and set(r[2].split(",")) <= BSD]
        bad = [i for i in need if res[i]["status"] != "pass"]
        want(need and not bad, "libbsd: darwin rows for fgetln/funopen/fpurge pass (%d) %s" % (len(need), bad or ""))
    want(summ["error"] == 0 and summ["fail"] == len(xf) and (rc == 0) == (not xf), "%s: exit %d, %s" % (n, rc, summ))
for n, named in (("neg-snprintf", {"pf.trunc", "pf.trunc.size1", "pf.trunc.null0", "pf.trunc.short1", "pf.trunc.multi"}),
                 ("neg-ungetc", {"ungetc.fseek", "ungetc.fseek.cur"})):
    res, summ, rc = load(n)
    failed = {i for i, r in res.items() if r["status"] == "fail"} - set(xfail.get(n, {}))
    want(rc != 0 and failed == named, "%s: exit %d, fails exactly %s" % (n, rc, sorted(failed)))
sys.exit(0 if ok else 1)
PY
echo "reports: $OUT"
[ $fail -eq 0 ] && echo "L05-3 PASS" || { echo "L05-3 FAIL"; exit 1; }
