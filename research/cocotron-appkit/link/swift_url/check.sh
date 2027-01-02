#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
mkdir "$out/dir"
touch "$out/a b" "$out/tool"
chmod 600 "$out/a b"
chmod 700 "$out/tool"
ln -s "a b" "$out/link"
swiftc -D TIROL_URL_HOST -emit-library -emit-module -module-name URLProbe \
  -emit-module-path "$out/URLProbe.swiftmodule" URL.swift Host.swift -o "$out/libURLProbe.so"
swiftc -I "$out" -L "$out" -lURLProbe Client.swift -o "$out/client"
LD_LIBRARY_PATH="$out:${LD_LIBRARY_PATH:-}" "$out/client" "$out"
