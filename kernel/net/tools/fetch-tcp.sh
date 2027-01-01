#!/bin/bash
# Stage original K06-1 sources. Its standalone manifest expects a private
# K06 checkout. Point the staged package at this K06 and its existing F10.
set -euo pipefail
cd "$(dirname "$0")/.."
tools/fetch-f10.sh
pin=e50de82e9cf6686f50fc51f43e26e6e0ca2ae394
git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch --depth=1 origin "$pin"
mkdir -p build/tcp
git -C ../.. archive "$pin:kernel/net-tcp" src Cargo.toml tests | tar -xC build/tcp
sed -i 's|build/kernel/net/build/f10/network|../f10/network|;s|build/kernel/net|../..|' build/tcp/Cargo.toml
mkdir -p build/tcp/build/kernel/net/tests/common
cp tests/common/hub.rs build/tcp/build/kernel/net/tests/common/
