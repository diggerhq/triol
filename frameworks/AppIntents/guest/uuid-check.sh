#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
localization=$(realpath -e "${1:?Localization.swift}")
uuid=$(realpath -e "${2:?UUID.swift}")
cd "$(dirname "$0")"
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
flags=(-frontend -parse-as-library -enable-library-evolution -swift-version 6 -O -emit-module -emit-object)
swiftc "${flags[@]}" -module-name Foundation "$localization" "$uuid" \
    -emit-module-path "$d/Foundation.swiftmodule" -o "$d/Foundation.o"
swiftc "${flags[@]}" -module-name AppIntents -I "$d" Entity.swift UUIDEntity.swift Properties.swift \
    -emit-module-path "$d/AppIntents.swiftmodule" -o "$d/Entity.o" \
    -emit-loaded-module-trace-path "$d/loaded.json"
python3 -I tests/module.py "$d/loaded.json" "$d/Foundation.swiftmodule"
swiftc -parse-as-library -I "$d" -emit-object tests/UUIDClient.swift -o "$d/Client.o"
witness='$s10Foundation4UUIDV10AppIntents27EntityIdentifierConvertibleADWP'
llvm-nm -ju "$d/Client.o" | grep -Fx "$witness"
swiftc -frontend -parse-as-library -enable-library-evolution -swift-version 6 -O \
    -module-name AppIntents -I "$d" -emit-object Entity.swift -o "$d/base.o"
if swiftc "$d/Client.o" "$d/base.o" "$d/Foundation.o" -o "$d/missing" 2>"$d/error"; then
    echo "unexpected link without the UUID conformance" >&2
    exit 1
fi
grep -Fq "$witness" "$d/error"
swiftc "$d/Client.o" "$d/Entity.o" "$d/Foundation.o" -o "$d/client"
"$d/client"
swiftc -parse-as-library -I "$d" -emit-object tests/PropertiesClient.swift -o "$d/PropertiesClient.o"
swiftc "$d/PropertiesClient.o" "$d/Entity.o" "$d/Foundation.o" -o "$d/properties"
"$d/properties"
if swiftc "$d/PropertiesClient.o" "$d/base.o" "$d/Foundation.o" -o "$d/bad" 2>"$d/omission"; then
    echo "unexpected link without entity properties" >&2
    exit 1
fi
grep -Fq '$s10AppIntents0A4EnumMp' "$d/omission"
grep -Fq '$s10AppIntents14EntityPropertyC12wrappedValuexvs' "$d/omission"
llvm-nm -gj --defined-only "$d/Entity.o" | sed 's/^/_/' | sort -u >"$d/names"
awk -F '\t' '$4 ~ /AppIntents.framework/ && $6 ~ /ghostty/ {print $5}' \
    ../../../research/v2-demand/matrix.tsv | sort -u >"$d/demand"
comm -12 "$d/demand" "$d/names" >"$d/matches"
echo "e5b4cdd9a733d2a4182e172e5899c65c13bcee7e7a4f7f6cc50578e413903875  $d/matches" | sha256sum -c -

swiftc "${flags[@]}" -module-name AppIntents -I "$d" Entity.swift UUIDEntity.swift Properties.swift Intent.swift \
    -emit-module-path "$d/AppIntents.swiftmodule" -o "$d/Intent.o" \
    -emit-loaded-module-trace-path "$d/intent-loaded.json"
python3 -I tests/module.py "$d/intent-loaded.json" "$d/Foundation.swiftmodule"
swiftc -swift-version 6 -module-name IntentClient -parse-as-library -I "$d" \
    -emit-object tests/IntentClient.swift -o "$d/IntentClient.o"
swiftc "$d/IntentClient.o" "$d/Intent.o" "$d/Foundation.o" -o "$d/intent"
"$d/intent"
if swiftc "$d/IntentClient.o" "$d/Entity.o" "$d/Foundation.o" -o "$d/bad" 2>"$d/no-intent"; then
    echo "unexpected link without AppIntent" >&2
    exit 1
fi
grep -Fq '$s10AppIntents0A6IntentMp' "$d/no-intent"
llvm-nm -gj --defined-only "$d/Intent.o" | sed 's/^/_/' | sort -u >"$d/intent-names"
comm -12 "$d/demand" "$d/intent-names" >"$d/intent-matches"
echo "344020332b2d86b80f503e0fce614a1e96ce871b937ffa4a2d9ef49a7be7b54f  $d/intent-matches" | sha256sum -c -
