#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
pin=97755465928cea07d8d71155c8bbcfe1655182d3
git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch --depth=1 origin "$pin"
mkdir -p build
git -C ../.. archive "$pin" kernel/net | tar -xC build
mkdir -p build/kernel/net/build/f10
ln -sfn "$PWD/../../drivers/network" build/kernel/net/build/f10/network
ln -sfn "$PWD/../vfs" build/kernel/vfs
