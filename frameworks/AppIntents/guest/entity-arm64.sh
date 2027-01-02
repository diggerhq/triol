#!/usr/bin/env bash
# Without a Foundation module this only compiles the isolated object.
sources=(Entity.swift)
digest=dbb3eff83bbaf0710f2b2bf3ad159d4a74ad561e2d149b7e8b453a2dbb6cb956
mode=${1:-}
if [[ $mode == --uuid || $mode == --properties || $mode == --intent ]]; then
    shift
    if (( $# < 4 )); then
        echo "$mode requires a combined Foundation module" >&2
        exit 2
    fi
    sources+=(UUIDEntity.swift)
    digest=488cf4693771f43fd171339f288d01e9c8a46baa15beca082535436deb5e84ab
    if [[ $mode != --uuid ]]; then
        sources+=(Properties.swift)
        digest=e5b4cdd9a733d2a4182e172e5899c65c13bcee7e7a4f7f6cc50578e413903875
    fi
    if [[ $mode == --intent ]]; then
        sources+=(Intent.swift)
        digest=344020332b2d86b80f503e0fce614a1e96ce871b937ffa4a2d9ef49a7be7b54f
    fi
fi
if (( $# != 3 && $# != 4 && $# != 6 )); then
    echo "usage: $0 [--uuid|--properties|--intent] CACHE RUNTIME OUT [Foundation.swiftmodule [Foundation SDK]]" >&2
    exit 2
fi
set -euo pipefail
export LC_ALL=C
cache=$(realpath "${1:?L15 cache}")
runtime=$(realpath "${2:?Darwin concurrency output}")
out=$(realpath -m "${3:?fresh output directory}")
if (( $# >= 4 )); then
    module=$(realpath -e "$4")
    test -f "$module"
fi
if (( $# == 6 )); then
    foundation=$(realpath -e "$5")
    sdk=$(realpath -e "$6")
fi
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
if (( $# == 3 )); then
    module=$out/Foundation.swiftmodule
    compile -module-name Foundation -emit-module FoundationInterface.swift -o "$module"
fi
compile -module-name AppIntents -I "$(dirname "$module")" -emit-object "${sources[@]}" \
    -emit-loaded-module-trace-path "$out/loaded.json" -o "$out/Entity.o"
python3 -I tests/module.py "$out/loaded.json" "$module"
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
echo "$digest  $out/matches" | sha256sum -c -
if (( $# == 6 )); then
    sw=$runtime/install/lib/swift
    extra=()
    if [[ $mode != --intent ]]; then
        compile -module-name AppIntents -parse-stdlib -emit-object Default.swift -o "$out/Default.o"
        extra+=("$out/Default.o")
    fi
    clang -target arm64-apple-macosx27.0 -c Projection.s -o "$out/Projection.o"
    link_entity() {
        ld64.lld -arch arm64 -platform_version macos 27 27 -syslibroot "$sdk" \
            -Z -ignore_auto_link -dylib -fixup_chains -adhoc_codesign -undefined error \
            -no_uuid -compatibility_version 1 -current_version 1 \
            -install_name /System/Library/Frameworks/AppIntents.framework/Versions/A/AppIntents \
            -o "$out/AppIntents" "${extra[@]}" "$out/Projection.o" "$out/Entity.o" \
            "$sw/libswiftCore.dylib" "$sw/libswift_Concurrency.dylib" \
            "$sdk/usr/lib/libobjc.A.dylib" "$sdk/usr/lib/libSystem.B.dylib" "$@"
    }
    if link_entity >"$out/omission.log" 2>&1; then
        echo "unexpected link without Foundation" >&2
        exit 1
    fi
    grep -Fq 'LocalizedStringResource' "$out/omission.log"
    link_entity "$foundation"
    llvm-nm -gjU "$out/AppIntents" | sort -u >"$out/public"
    cp "$out/matches" "$out/expected"
    printf '%s\n' '_$s10AppIntents0A6IntentPAAE04openA7WhenRunSbvgZ' \
        '_$s10AppIntents15IntentParameterC14projectedValueACyxGvg' >>"$out/expected"
    sort -u -o "$out/expected" "$out/expected"
    comm -12 "$out/demand" "$out/public" >"$out/actual"
    diff -u "$out/expected" "$out/actual"
fi
