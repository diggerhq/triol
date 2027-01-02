#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export LC_ALL=C TZ=UTC
unset ICU_DATA
work=$(mktemp -d "${TMPDIR:-/tmp}/tirol-icu.XXXXXXXX")
echo "Build and logs: $work"
cd "$work"
jobs=${JOBS:-8}
fetch() {
    if [[ -n $2 ]]; then
        cp "$2" "$1"
    else
        curl -fsSL "https://github.com/unicode-org/icu/releases/download/release-78.3/$1" -o "$1"
    fi
    echo "$3  $1" | sha256sum -c -
}
fetch icu4c-78.3-sources.tgz "${TIROL_ICU_TARBALL:-}" 3a2e7a47604ba702f345878308e6fefeca612ee895cf4a5f222e7955fabfe0c0
fetch icu4c-78.3-data.zip "${TIROL_ICU_DATA_ZIP:-}" 9d8b3899096aeb83e4e21ef8a40fec9e03b28db18c48452efac882ce25a91e27

# The release's precompiled archive would bypass the data builder entirely.
tar --exclude='*/data/in/*.dat' -xzf icu4c-78.3-sources.tgz
unzip -qo icu4c-78.3-data.zip -d icu/source
mkdir host positive negative
build() {
    cd host
    ICU_DATA_FILTER_FILE="$here/filter.json" CFLAGS=-O0 CXXFLAGS=-O0 \
        ../icu/source/configure --with-data-packaging=archive --disable-samples --disable-extras
    make -j"$jobs"
    make -C test/cintltst -j"$jobs"
    mv data/out ../first
    make -C data -j"$jobs"
}
trap 'tail -40 build.log' ERR
(build) >build.log 2>&1
trap - ERR

dat=icudt78l.dat
cmp "first/$dat" "host/data/out/$dat"
cp "first/$dat" positive/
sha256sum "first/$dat" "host/data/out/$dat"
wc -c "positive/$dat"
export LD_LIBRARY_PATH="$work/host/lib:$work/host/stubdata:$work/host/tools/ctestfw"
host/bin/icupkg -l "positive/$dat" >contents.txt
diff -u "$here/contents.txt" contents.txt
echo "d8cbb390dfd6c94d68b23f9f6054537edb248298cddc5cf00061df69b3663ff5  positive/$dat" | sha256sum -c -

# Run each subtree separately so a later success cannot mask a failure.
line=/tstxtbd/cbiapts/TestBreakIteratorCAPI
suite=host/test/cintltst/cintltst
for test in "$line" \
    /tscoll/cmsccoll/TestStrCollIdenticalPrefix \
    /tsnorm/cnormtst/TestCompatDecompCompose \
    /tsutil/cstrcase/TestCaseFolding \
    /tsformat/cnumtst/TestSignificantDigits \
    /tsformat/cdattst/TestFormatForFields
do
    ICU_DATA="$work/positive" "$suite" "$test" 2>&1 | tee -a positive.log
done

# Keep word and sentence rules so the same test reaches ubrk_open(UBRK_LINE).
host/bin/icupkg --ignore-deps -r 'brkitr/line*.brk' "positive/$dat" "negative/$dat"
status=0
ICU_DATA="$work/negative" "$suite" "$line" >negative.log 2>&1 || status=$?
cat negative.log
test "$status" = 1
grep -Fq 'Error in ubrk_open() for line breakiterator: U_FILE_ACCESS_ERROR' negative.log
grep -Fq 'Total errors: 1' negative.log
echo "PASS: reproducible archive, six ICU tests and expected line-break failure"
