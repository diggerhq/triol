#!/bin/sh
# Run sweep.py in debian:trixie (LLVM 19 from Debian). usage: sweep.sh <out-dir> [sweep.py args]
# Needs docker or podman and network access to codeload.github.com.
set -eu
OUT=$(mkdir -p "$1/logs" && cd "$1" && pwd); shift
REPO=$(cd "$(dirname "$0")/../.." && pwd)
ENGINE=${ENGINE:-$(command -v docker || command -v podman)}
exec "$ENGINE" run --rm -v "$REPO:/repo:ro" -v "$OUT:/out" -e LLVM_SUFFIX= \
  docker.io/library/debian:trixie sh -c '
    set -e
    for t in 1 2 3 4 5; do apt-get update -qq && break; sleep 10; done
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
      clang-19 lld-19 llvm-19 python3 ca-certificates qemu-system-arm >/dev/null
    export PATH=/usr/lib/llvm-19/bin:$PATH
    python3 -I /repo/research/apple-oss-userland/sweep.py /out "$@" 2>&1 | tee /out/logs/build.log
  ' sh "$@"
