#!/bin/bash
# Run inside the scratch directory prepared by check.sh.
set -euo pipefail
w=$PWD
n01=$w/research/foundation-choice
surface=$w/research/objc-link-surface
d=$w/src/darling
export N01_ONLY='^(darling-foundation|darling-corefoundation|darling-cfnetwork|darling-cocotron/CoreAutoLayout)/'
(cd "$n01" && python3 -I tools/compile.py candidates.json "$w/src" "$d" \
    "$w/work" "$w/build.json" "${JOBS:-8}")
python3 -I "$surface/tools/extract.py" build.json work symbols.tsv failures.tsv
cmp symbols.tsv "$surface/results/symbols.tsv"
clang -target arm64-apple-macosx11 -nostdinc -isystem "$(clang -print-resource-dir)/include" \
    -isystem "$d/src/include" \
    -isystem "$d/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include" \
    -I work/objc4-include -fno-objc-arc -c "$surface/tests/consumer.m" -o consumer.o
cp -R "$surface/results" results
cp r01.tbd results/libobjc.tbd
python3 -I "$surface/tools/link.py" build.json work/obj/darling-foundation consumer.o \
    results link research/v2-demand/matrix.tsv
cmp results/link-undefined.tsv "$surface/results/link-undefined.tsv"
