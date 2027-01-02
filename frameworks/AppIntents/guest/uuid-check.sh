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
swiftc "${flags[@]}" -module-name AppIntents -I "$d" Entity.swift UUIDEntity.swift \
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
