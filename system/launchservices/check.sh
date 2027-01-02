#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cc=${CC:-cc}
"$cc" --version | head -1
python3 --version
sha256sum tests/vector.json
python3 -I tests/check.py "$out"
compile() {
    "$cc" -std=c11 -Wall -Wextra -Werror -pedantic -O2 -I"$out" \
        ls.c bundle.c open.c "$@"
}
compile tests/registry.c -o "$out/registry"
"$out/registry"
echo 'registry assertions passed'
compile main.c tests/runtime.c -o "$out/open"
python3 -I tests/check.py "$out" run
