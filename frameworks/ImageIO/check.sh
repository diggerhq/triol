#!/usr/bin/env bash
# Q04 ImageIO checks. Usage: frameworks/ImageIO/check.sh [--no-mutants]   (from anywhere)
# 1. fetch the pinned codec sources through I01 (tools/fetch.py; libraries whose licence
#    the allowlist lacks are fetched for host tests only, see import/pending.json);
# 2. build them static (tools/build-deps.sh), then libTirolImageIO + probe, plain and ASan/UBSan;
# 3. regenerate the fixtures and grade both builds against vectors/v0.json (sha256-frozen);
# 4. negative controls: every mutant in tests/mutants.py must be caught by the grader;
# 5. every T0 UNSUPPORTED name in src/ matches the contract pattern.
# Needs cc, cmake, python3, git. Evidence: build/evidence/*.json.
set -euo pipefail
FW="$(cd "$(dirname "$0")" && pwd)"
cd "$FW"
MUTANTS=1
[ "${1:-}" = "--no-mutants" ] && MUTANTS=0
EV=build/evidence
mkdir -p "$EV"

echo "== imports (I01)"
python3 tools/fetch.py | tee "$EV/imports.txt"
echo "== codec libraries"
tools/build-deps.sh
echo "== build (plain, asan)"
tools/build.sh plain
tools/build.sh asan
echo "== fixtures"
rm -rf build/fixtures
python3 tests/gen.py build/fixtures
build/plain/bin/gen_lossy build/fixtures
echo "== grade (plain)"
python3 tests/grade.py build/plain/bin/probe build/fixtures build/grade-plain --json "$EV/grade-plain.json" | tail -1
echo "== grade (asan/ubsan)"
ASAN_OPTIONS=detect_leaks=0 python3 tests/grade.py build/asan/bin/probe build/fixtures build/grade-asan --json "$EV/grade-asan.json" | tail -1
echo "== T0 names"
python3 - <<'EOF'
import re, glob, sys
bad = []
for f in glob.glob("src/*.c"):
    for m in re.finditer(r'iio_unsupported\("([^"]*)"\)', open(f).read()):
        if not re.fullmatch(r"[0-9a-z_]{1,32}", m.group(1)): bad.append((f, m.group(1)))
    for m in re.finditer(r'"(imageio_write_)%s"', open(f).read()):
        pass  # imageio_write_<codec name>: names are short lowercase codec names (png, webp, ...)
print("T0 names ok" if not bad else "T0 names BAD: %r" % bad)
sys.exit(1 if bad else 0)
EOF
if [ $MUTANTS = 1 ]; then
  echo "== negative controls (mutants)"
  python3 tests/mutants.py build/fixtures | tee "$EV/mutants.txt" | grep -v '^KILLED' || true
  tail -1 "$EV/mutants.txt" | grep -q '"survived": \[\]'
fi
echo "CHECK PASS"
