#!/usr/bin/env bash
# L15 compile-only check. Leave undefined references visible for strict linking.
set -euo pipefail
export LC_ALL=C
cache=$(realpath "${1:?L15 cache}")
runtime=$(realpath "${2:?Darwin concurrency output}")
out=$(realpath -m "${3:?fresh output directory}")
mkdir "$out"
cd "$(dirname "$0")"
res=$runtime/res
compiler=("$cache/tc/usr/bin/swiftc" -frontend -target arm64-apple-macosx27.0
    -sdk "$runtime/sysroot" -resource-dir "$res"
    -Xcc "-fmodule-map-file=$res/shims/module.modulemap"
    -disable-readonly-static-objects -module-cache-path "$out/cache"
    -disable-implicit-string-processing-module-import -parse-as-library
    -enable-library-evolution -swift-version 6 -O)
compile() {
    LD_LIBRARY_PATH="$cache/hostlibs" "${compiler[@]}" "$@"
}
compile -module-name Foundation -emit-module FoundationInterface.swift -o "$out/Foundation.swiftmodule"
compile -module-name AppIntents -I "$out" -emit-object Entity.swift -o "$out/Entity.o"
llvm-nm -gj --defined-only "$out/Entity.o" | sort -u >"$out/names"
llvm-nm -ju "$out/Entity.o" | sort -u >"$out/undefined"
for symbol in '23LocalizedStringResourceVMa' '23LocalizedStringResourceVMn' \
              '40CustomLocalizedStringResourceConvertibleMp'; do
    grep -Fxq '_$s10Foundation'"$symbol" "$out/undefined"
done
awk -F '\t' '$4 ~ /AppIntents.framework/ && $6 ~ /ghostty/ {print $5}' \
    ../../../research/v2-demand/matrix.tsv | sort -u >"$out/demand"
comm -12 "$out/demand" "$out/names" >"$out/matches"
grep -Fxq '_$s10AppIntents0A6EntityMp' "$out/matches"
echo "dbb3eff83bbaf0710f2b2bf3ad159d4a74ad561e2d149b7e8b453a2dbb6cb956  $out/matches" | sha256sum -c -
