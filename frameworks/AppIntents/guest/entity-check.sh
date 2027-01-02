#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")"
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
flags=(-parse-as-library -enable-library-evolution -swift-version 6)
swiftc "${flags[@]}" -emit-module -module-name Foundation FoundationInterface.swift \
    -o "$d/Foundation.swiftmodule"
swiftc -frontend "${flags[@]}" -module-name AppIntents -I "$d" -O -emit-module -emit-object \
    -emit-loaded-module-trace-path "$d/loaded.json" Entity.swift -o "$d/Entity.o" -emit-module-path "$d/AppIntents.swiftmodule"
python3 -I tests/module.py "$d/loaded.json" "$d/Foundation.swiftmodule"
mkdir "$d/wrong"
cp "$d/Foundation.swiftmodule" "$d/wrong/"
if python3 -I tests/module.py "$d/loaded.json" "$d/wrong/Foundation.swiftmodule" 2>/dev/null; then
    echo "accepted a different module path" >&2
    exit 1
fi
# The interface supplies no code. Link an independently compiled, nonempty
# resource only into the test client, exercising resilient layout across modules.
swiftc "${flags[@]}" -module-name Foundation -emit-module -emit-object tests/Resource.swift \
    -o "$d/Resource.o" -emit-module-path "$d/Foundation.swiftmodule"
swiftc -parse-as-library -I "$d" -emit-object tests/EntityClient.swift -o "$d/Client.o"
if swiftc "$d/Client.o" "$d/Entity.o" -o "$d/missing" 2>"$d/error"; then
    echo "unexpected link without Foundation" >&2
    exit 1
fi
grep -Fq 'LocalizedStringResource' "$d/error"
swiftc "$d/Client.o" "$d/Entity.o" "$d/Resource.o" -o "$d/client"
"$d/client"
llvm-nm -gj --defined-only "$d/Entity.o" | sed 's/^/_/' | sort -u >"$d/names"
awk -F '\t' '$4 ~ /AppIntents.framework/ && $6 ~ /ghostty/ {print $5}' \
    ../../../research/v2-demand/matrix.tsv | sort -u >"$d/demand"
comm -12 "$d/demand" "$d/names" >"$d/matches"
grep -Fxq '_$s10AppIntents0A6EntityMp' "$d/matches"
echo "dbb3eff83bbaf0710f2b2bf3ad159d4a74ad561e2d149b7e8b453a2dbb6cb956  $d/matches" | sha256sum -c -
echo "PASS 73 Ghostty AppIntents names including weak imports"
